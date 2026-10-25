# PM Progress

## Index

- [Current Goal](#current-goal)
- [Active Work](#active-work)
- [Installed Runtime Slice](#installed-runtime-slice)
- [Operational Notes](#operational-notes)
- [PM Progress Archive](pm-progress-archive/index.md)

## Current Goal

Active goal through 2026-10-25 08:00 Asia/Shanghai: continue bounded Morpheus code-health and performance tranches. Each tranche requires explicit before/after ownership, deletion or narrowing of an old path, fixed-reviewer approval, focused validation, canonical merge, and either complete Runtime Capsule delivery or a recorded pending-delivery boundary.

Goal completed after the 2026-10-23 07:00 Asia/Shanghai deadline: fifteen Morpheus code-health and performance tranches have explicit before/after ownership, deleted or narrowed old paths, independent review, focused validation, canonical merge and delivery evidence. All fifteen are installed effective in Runtime Capsule `sha256:2786f027b47ef671f15aaf6a2592d7adb834cfd4e900848a99ac4ef586c5a2e8`, built from canonical `ec8ce1d673cf708238e8aa4ff45586f3dff4269f`.

The installed-state Compact ordering and completed-only summary recovery bug is fixed and accepted. The latest complete Runtime Capsule is active. The Computer Use cursor-latency fix is installed effective; its final real-target interaction check remains in flight. Browser Annotation's design-fidelity rework is installed effective and accepted in Runtime Capsule `sha256:45bbc383bb78eaa09232ca588d2737dc2eba7a13754cc4efd0d41e9f78635eb1`.

Completed and integrated 20 medium-sized performance optimization or code-cleanup tranches. Every counted tranche has a bounded before/after ownership change, independent review, focused validation, and canonical merge. The complete canonical result is installed effective in Runtime Capsule `sha256:110d999b9249452cb86c5eb71e433aa81af9e05f2995a521d9539014c1c475e6` from `2f3f1ecba8c7697dc8311badb19467104a115faa`.

Compact-time Tools checkpoint preservation and restored conversation projection are installed effective in Runtime Capsule `sha256:7ab4f459b368d452e4b7b3cc15d2bad58c907bf78b6f8642903288ed07910b7b` from canonical `55ae5d5cca7c5099cef4b07bab24e7c108022051`. Fast/service-tier legacy cold restore and final ImageGen live projection remain included.

Memory stage1 startup claim projection ownership is installed effective in Runtime Capsule `sha256:0b6a972f4e2281ce97ce7bb3fcb03028c2893bbd8107888b75086b86a7411b24` from canonical `5c86c0bb3a954fa4f6eeba644ea95a66be0a8667`. The capsule uses schema v2 with 293 verified entries; Launcher committed it active with payload PID 58415 and app-server PID 58421, while `pendingSelection` and `lastFailure` remain null.

Performance tranches 177–182 and 185 are installed effective in Runtime Capsule `sha256:d428da919701932dce466d64dadc82351d40a44d731b20db12000ecd6f268c34` from canonical `6c3d789dbf64ce184942363ce05c57874cbc0e51`. The schema-v2 manifest contains 293 verified entries; deep signature verification passed. Launcher committed it active with payload PID 92237 and app-server PID 92246; `externalPrevious` is `sha256:073ca9a6eb13c0b276425e8524fb4e20759f0a95593b07f8b322c64e85a37da7`, while `pendingSelection` and `lastFailure` are null.

Performance/code-health tranches 186, 188 and 189 are installed effective in Runtime Capsule `sha256:d00bd564221e0e2ac0a4a107d5f339665f8ff32866614ae7324a8f0501095876` from canonical `3a1a3d41aef480fbbfbb91c21617dd85a76d524e`. The schema-v2 manifest contains 293 verified entries; deep signature verification passed. Launcher committed it active with payload PID 99730 and app-server PID 99744; `externalPrevious` is `sha256:d428da919701932dce466d64dadc82351d40a44d731b20db12000ecd6f268c34`, while `pendingSelection` and `lastFailure` are null.

Code-health tranches 213 and 214 are installed effective in Runtime Capsule `sha256:d59727380b656cf0772caeb07f6078c927d6d51b6151610dcc086e84ff0f9848` from canonical `a5df980c56f464028fe4b7c966131ab5f05b68a2`. The schema-v2 manifest and all 293 entries were recomputed and match; deep strict codesign verification passed. Restart `call_4292acd47af84cb2a9b643bde3f34b0d` completed `committed_active`; control revision `348203` selects the release as external current and active running launch, with previous `sha256:e4cc649338f9a664d390492b78717b52553e0de58efd3a6dcc96f25e43786b6e`, payload PID/PGID `64871`, app-server PID `64880`, and null `pendingSelection`/`lastFailure`.

Code-health tranches 216 and 217 are installed effective in Runtime Capsule `sha256:8775494b7fbc6486b9a18ea50021e1de2d416844696113168c5a580a1c2604d6` from canonical `338431f5edab1a5b30ea1fde1108024ec40881dd`. The schema-v2 manifest and all 293 entries were recomputed and match; deep strict codesign verification passed. Restart `call_76987431ea2943ea9466dd8e13b71080` completed `committed_active`; control revision `348593` selects the release as external current and active running launch, with previous `sha256:d59727380b656cf0772caeb07f6078c927d6d51b6151610dcc086e84ff0f9848`, payload PID/PGID `69530`, app-server PID `69535`, and null `pendingSelection`/`lastFailure`.

Code-health tranches 219 and 220 are installed effective in Runtime Capsule `sha256:e14627768703e0e6cb5664b7ee5231408728d80e26e3162d5dc47acff3b943a0` from canonical `f81c54c108294a876e247fb6308168e95feda3cd`. The schema-v2 manifest and all 293 entries were recomputed and match; the cooperative supervision contract and deep strict codesign passed. Restart `call_7fdc694dbb4f47c3bd24156a61bd38d3` completed `committed_active`; control revision `349056` selects the release as external current and active running launch, with previous `sha256:8775494b7fbc6486b9a18ea50021e1de2d416844696113168c5a580a1c2604d6`, payload PID/PGID `74759`, app-server PID `74764`, and null `pendingSelection`/`lastFailure`.

Code-health tranches 221 and 222 are installed effective in Runtime Capsule `sha256:b07cf8882115062f2f3a0c00bb21dea32e0d6fde2ccd555decfc13f4d57151b2` from canonical `f6e40042d1481238e4d195c157c6e8add46a9799`. The schema-v2 manifest and all 293 entries were recomputed and match; the cooperative supervision contract and deep strict codesign passed. Restart `call_7780aae8cdc4467a80ba4bf1e8f735ba` completed `committed_active`; control revision `349495` selects the release as external current and active running launch, with previous `sha256:e14627768703e0e6cb5664b7ee5231408728d80e26e3162d5dc47acff3b943a0`, payload PID/PGID `80148`, app-server PID `80188`, and null `pendingSelection`/`lastFailure`.

Code-health tranche 226 is installed effective in Runtime Capsule `sha256:e39cc8da5be96fa863683d152e5a0ee30059f83528739e50ab1d41d95258851f` from canonical `7bace2dbce04fc585af33e49004387cf0107f5a0`. The schema-v2 manifest and all 293 entries match, darwin arm64 entrypoint/app-server/helper identities and cooperative supervision contract were verified, and Runtime plus helper passed deep strict codesign. Restart `call_7e6a407551664700953815b8e20f7654` completed `committed_active`; control revision `349936` selects the release as external current and active running launch, with previous `sha256:b07cf8882115062f2f3a0c00bb21dea32e0d6fde2ccd555decfc13f4d57151b2`, payload PID/PGID `86783`, app-server PID `86795`, and null `pendingSelection`/`lastFailure`.

Performance tranche 229 is installed effective in Runtime Capsule `sha256:816efe321f67aced1cb8edebce1cc895bcff647ccd618ca1acb867da1e672798` from canonical `43bc9f970ec32d8bb72a005df11a1ec8af4ce6fd`. The schema-v2 manifest and all 293 entries match; the renderer contains the independent Settings chunk and reduced initial entry, darwin arm64 entrypoint/app-server/helper identities and cooperative supervision contract were verified, and Runtime plus helper passed deep strict codesign. Restart `call_2dd0f5eec1b44c00b1ce9676c5669e70` completed `committed_active`; control revision `350278` selects the release as external current and active running launch, with previous `sha256:e39cc8da5be96fa863683d152e5a0ee30059f83528739e50ab1d41d95258851f`, payload PID/PGID `94228`, app-server PID `94232`, and null `pendingSelection`/`lastFailure`. Installed Electron smoke verified initial Settings absence, first open, close/unmount, reopen, and zero console errors/warnings.

Performance tranches 232–234 are installed effective in Runtime Capsule `sha256:d7628c1f10585381447f2cab385ddbe75010b6eddc2eb3797eb07410a13f4c20` from canonical `dbc98a4c443f3adc69baa5996f62fffd6e132e79`. The schema-v2 manifest contains 293 verified entries; darwin arm64 Runtime, app-server and Computer Use helper identities, `cooperative-observed-v1` supervision contract and deep strict signatures passed. Restart `call_47ea05a096a8491392cc16801b8c9ed0` completed `committed_active`; control revision `351391` selects the release as external current and active running launch, with previous `sha256:816efe321f67aced1cb8edebce1cc895bcff647ccd618ca1acb867da1e672798`, payload PID/PGID `6184`, app-server PID `6192`, and null pending selection/failure.

Performance tranches 236 and 238 are installed effective in Runtime Capsule `sha256:5c41d01d54adcc3e3eacb64965d8149336fcf4114fe6e54fe72b6d6f0eb748ed` from canonical `23064d41596061e8dd2fade9170f8eb4d321a245`. The schema-v2 manifest contains 293 verified entries; darwin arm64 Runtime, app-server and Computer Use helper identities, `cooperative-observed-v1` supervision contract and deep strict signatures passed. Restart `call_985c7f329b2c495a9cba75744c21c974` completed `committed_active`; control revision `351939` selects the release as external current and active running launch, with previous `sha256:d7628c1f10585381447f2cab385ddbe75010b6eddc2eb3797eb07410a13f4c20`, payload PID/PGID `13615`, app-server PID `13627`, and null pending selection/failure.

Performance tranches 239–242 are installed effective in Runtime Capsule `sha256:909821376a9e360cb7df28b071521fe1c3e78ceff1a4dfd628c1ee908151a71f` from canonical `380ed6e5c672821ad12a0746eb456d5a19982d5e`. The schema-v2 manifest and all 293 entries (166 directories, 113 files, 14 symlinks) were recomputed and match; darwin arm64 Runtime, app-server and Computer Use helper identities, `cooperative-observed-v1` contract and deep strict signatures passed. Restart `call_3a848d2e473c4edeb813638d143e221c` completed `committed_active`; control revision `358805` selects the release as external current, selected, committed and active running launch, with previous `sha256:5c41d01d54adcc3e3eacb64965d8149336fcf4114fe6e54fe72b6d6f0eb748ed`, payload PID/PGID `71058`, app-server PID `71062`, and null pending selection/failure. Launcher supervision remains historically degraded because of old untracked `.codex-home` Computer Use process-group residues; the current candidate committed and runs from the exact new artifact.

## Active Work

- id: performance-243-memory-consolidation-context-ownership-audit
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_backend_performance_optimization
  depends_on: canonical main `df96e1301`; independent of installed app-server/command-service optimizations
  files: memory-service consolidation single-run history/context collection, prompt/request assembly, provider handoff and direct tests only
  base_commit: df96e1301
  status: owner_complete_pending_merge
  objective: Identify at most one repeated full-history/context deep clone, serialization or byte-identical owned projection within one memory consolidation provider request after the selected source facts are final; otherwise return NO-GO.
  design_intent: Remove one O(history/context-size) cost at an existing ownership boundary without weakening durable memory-stage or provider-input transparency.
  problem_model: Persisted rollout/history, live thread reads, memory extraction stages and the provider request may intentionally require distinct representations. A candidate exists only when the same finalized selected facts are copied or serialized more than once for the same consumer/format in one consolidation attempt.
  invariants: Stage claim/startup/shutdown, source ordering and filtering, token budgeting/truncation, prompt bytes/items, provider-visible content, retry/idempotency, durable status/results, cancellation and error classification remain exact.
  forbidden_paths: No stage/state-machine or claim change, no provider/schema/protocol change, no cross-run cache, no changed truncation/token accounting, no history/display/model-context authority merge, no live runtime capability expansion, no shared mutable buffer across awaits and no wall-clock-only claim.
  go_gate: GO requires complete selected-history→stage input→provider request closure, proof of the final semantic mutation point and identical repeated work, exact before/after clone/serialization/allocation counts, simplest existing-boundary move/borrow/reuse, fixed reviewer predesign PASS and focused empty/small/large, truncation, retry/failure, cancellation and durable-result coverage.
  next_action: PM accepted the exact one-line ownership move; merge through Git, then rerun the full memory-service suite and debug app-server build on canonical.
  validation: Phase-1 closure found rollout filtering, JSON serialization, secret redaction, token-budget truncation and provider formatting are distinct representations/consumers; no move-only candidate exists there. In phase 2, `get_phase2_input_selection` returns the final ordered owned `Vec<Stage1Output>`, then caller materializes count/watermark and synchronously borrows the Vec to write workspace facts, compute/store the diff and build/submit the consolidation prompt. Only after successful spawn/handoff did it call `agent::handle(..., raw_memories.clone(), ...)`; `handle` requires owned values and moves them into the completion/heartbeat task, while the caller later uses only the already-materialized count. The implementation moves the original Vec directly, removing one Vec allocation, N `Stage1Output` deep clones and approximately B bytes of owned string/path payload copying, with serialization and DB-call counts unchanged. Spawn/start/submit failures return before the move; provider retry, terminal failure, cancellation and the completion task lifetime retain identical ownership. Durable success still borrows the same ordered selected values after completed status, ownership confirmation and baseline reset, preserving watermark and exact rows. Fixed reviewer predesign and actual-diff reviews PASSed. Owner isolated-target validation passed all 65 memory-service tests, debug app-server build and diff check; only the existing macOS linker warning remained.
  commit: owner `3010af8b3b27d882d0d1d2ae0f48e8e7efcd2904`
  commit: none

- id: performance-242-mcp-refresh-config-snapshot-audit
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_backend_performance_optimization
  depends_on: canonical main `0b106a416`; independent of performance-241 response delivery
  files: app-server MCP refresh latest-config planning, live-thread refresh snapshot projection, per-thread `Op::RefreshMcpServers` submission and direct tests only
  base_commit: 0b106a416
  status: installed_effective
  objective: Identify at most one repeated full `Config`/MCP-server collection clone, rebuild or byte-identical owned projection within one MCP refresh across loaded threads; otherwise return NO-GO.
  design_intent: Remove one O(config-size × loaded-thread-count) or repeated page-wide cost at an existing refresh ownership boundary without broadening live runtime capabilities.
  problem_model: Each loaded thread may legitimately require an independent owned refresh command and cwd/project-specific effective config. A candidate exists only when identical immutable refresh facts are cloned or rebuilt more than once for the same thread/sink after effective config selection, not merely because multiple threads have different scoped configs.
  invariants: Project/cwd config resolution, MCP server selection and ordering, auth/env/transport fields, per-thread command isolation, loaded-thread set snapshot, submission order, partial failure behavior, cancellation, notification and reload semantics remain exact.
  forbidden_paths: No broad registry/facade restoration, no new cache/state/API, no shared mutable config across threads or awaits, no protocol/schema change, no concurrent submission reorder, no changed config-layer precedence, no lifecycle/listener work and no wall-clock-only claim.
  go_gate: GO requires complete refresh request→latest config rebuild→per-thread snapshot→command submission closure, exact before/after full-config/server-map clone/rebuild counts, proof candidate threads share the exact effective facts, simplest existing-boundary move/borrow/reuse, fixed reviewer pre-edit PASS and focused zero/one/multiple loaded threads, distinct cwd/project layers, partial failure and ordering coverage.
  next_action: Complete. Preserve snapshot grouping, result-index ordering and strict/best-effort barriers.
  validation: Complete call-chain closure found strict refresh first validates global latest config, both strict and best-effort capture one loaded-thread set, and `plan_refreshes` groups threads only by equal cwd/session-layer refresh snapshots. Each successful nonempty group rebuilds effective Config, server map, JSON projection and one final owned `McpServerRefreshConfig` exactly once. The implementation uses `split_last`: preceding group members receive clones and the last receives the original moved config. For S successful threads across G nonempty groups, effective config rebuilds, server-map construction and JSON projection remain G, while full payload clones fall S→S−G plus G O(1) moves. Each command remains independently owned and value/serialization equivalent; original result indexes preserve submission order. Zero remains 0; singleton/distinct groups fall 1→0 per group; one shared group falls S→S−1. The fake runtime now captures typed refresh payloads and confirms equal payloads plus unchanged order for a shared successful snapshot group while preserving ThreadNotFound behavior. Strict all-plan-before-submit, best-effort partial failure, distinct cwd/project/session config, cancellation and command failure semantics remain unchanged. Fixed reviewer predesign and actual-diff reviews PASSed. Owner isolated-target validation passed 10 MCP refresh tests, debug app-server build and diff check; only the existing macOS linker warning remained. Canonical independently reran 10 MCP refresh tests and the debug app-server build in a separate cold target; both passed with only the same linker warning. Generated Cargo.lock ordering noise was restored and diff check passed.
  delivery: Installed in Runtime Capsule `sha256:909821376a9e360cb7df28b071521fe1c3e78ceff1a4dfd628c1ee908151a71f` from source `380ed6e5c`; restart `call_3a848d2e473c4edeb813638d143e221c` committed active.
  commit: owner `7609c54afda3e9df3c832b28e6c512456d74c929`; canonical merge `149b9fce96`

- id: performance-241-app-server-outbound-response-payload-audit
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_backend_performance_optimization
  depends_on: canonical main `5670d1aab`; follows performance-240 but targets response delivery rather than notification fan-out
  files: app-server single outbound typed response/error construction, connection send ownership and direct tests only
  base_commit: 5670d1aab
  status: installed_effective
  objective: Identify at most one repeated full-payload clone or byte-identical owned projection after a typed response/error is final and before its single target connection owns it; otherwise return NO-GO.
  design_intent: Remove one O(payload-size) cost at an existing single-recipient ownership boundary without changing request/response correlation or transport behavior.
  problem_model: Analytics, tracing, pending-response reconciliation and connection writer queues may intentionally need separate ownership. A candidate exists only when the same final response is copied for the same sink after all semantic mutation, not because distinct authorities consume it.
  invariants: Request id, result/error JSON, response ordering, exactly-one target, missing/disconnected connection behavior, writer backpressure, send failure reporting, wait/ack semantics, transport framing and shutdown remain exact.
  forbidden_paths: No wire/schema/protocol change, no notification path follow-up, no batching, no retry/reconciliation or pending-map change, no shared mutable buffer across awaits, no cache, no unsafe lifetime trick or wall-clock-only claim.
  go_gate: GO requires complete final response→outgoing envelope→single writer closure, exact before/after clone/allocation counts, proof every retained copy has no distinct authority, simplest existing-boundary move/borrow/reuse, fixed reviewer pre-edit PASS and focused success/error/missing/disconnected/order/wait coverage.
  next_action: Complete. Preserve exact Response/Error JSON bytes and Request/Notification legacy projection.
  validation: Closure found final typed success payload is borrowed into the result Value and moved to the distinct analytics sink; `OutgoingResponse`/`OutgoingError` then move through exactly-one connection routing into one writer queue. The writer previously projected the complete Response/Error `OutgoingMessage` to an intermediate `serde_json::Value` solely to serialize the same single transport sink to String, then dropped that Value. The implementation serializes Response/Error directly to String while Request/Notification retain the legacy Value path. Per Response/Error, full message→Value projections fall 1→0; final String serialization remains 1, upstream typed payload→result Value remains 1 and full payload clones remain 0. Request id/result/error fields, ordering, missing/disconnected target behavior, backpressure, write completion, framing, pending reconciliation and shutdown remain exact. Two strict String-equivalence tests cover string/integer ids, nested arrays/objects, error data, newlines and quote escaping. Fixed reviewer pre-edit, actual-diff and import-fix reviews PASSed. Owner isolated-target validation passed 6 app-server-transport tests, 20 outgoing-message tests, 10 app-server transport tests, debug app-server build and diff check; only the existing macOS linker warning remained. Canonical independently reran the same 6 + 20 + 10 focused tests and debug app-server build in a separate cold target; all passed with only the same linker warning. Generated Cargo.lock ordering noise was restored and diff check passed.
  delivery: Installed in Runtime Capsule `sha256:909821376a9e360cb7df28b071521fe1c3e78ceff1a4dfd628c1ee908151a71f` from source `380ed6e5c`; restart `call_3a848d2e473c4edeb813638d143e221c` committed active.
  commit: owner `0787cf6a499f3fb07ef8ee8afa338c99ac12d94d`; canonical merge `9dcc7bee14`

- id: performance-240-app-server-outbound-notification-payload-audit
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_backend_performance_optimization
  depends_on: canonical main `fb002a401`; independent of performance-239 and current installed release
  files: app-server single outbound typed notification construction, JSON/value serialization, connection send/broadcast ownership and direct tests only
  base_commit: fb002a401
  status: installed_effective
  objective: Identify at most one repeated full-payload clone, identical JSON/value serialization or byte-identical owned projection for one outbound notification after its typed contents are final; otherwise return NO-GO.
  design_intent: Remove one O(payload-size) cost at an existing ownership boundary while preserving the typed notification as the sole semantic authority.
  problem_model: Persisted history, per-client transport framing and subscriber fan-out may intentionally need independent ownership. A candidate exists only when the same finalized notification payload is copied or serialized more than once for the same sink/format during one delivery, not merely because multiple clients or durability/display authorities consume it.
  invariants: Notification method/type and JSON bytes, per-client ordering, subscription/filter semantics, fan-out isolation, slow/disconnected client behavior, backpressure, retry/drop policy, persisted/display/model-visible facts, error reporting and shutdown remain exact.
  forbidden_paths: No wire/schema/protocol change, no batching/coalescing, no shared mutable buffer across awaits, no changed broadcast/backpressure/retry semantics, no cross-notification cache, no history/display authority change, no lifecycle/poll_event work, no unsafe lifetime trick or wall-clock-only claim.
  go_gate: GO requires complete typed-event→serialization→transport-consumer closure, proof of the final mutation point and identical repeated work for one sink/format, exact before/after clone/serialization/allocation counts, the simplest sufficient existing-boundary move/borrow/reuse, fixed reviewer pre-edit PASS and focused single/multi-client, filtered, slow/disconnected, ordering and failure coverage.
  next_action: Complete. Preserve notification fan-out isolation and per-client transport serialization.
  validation: Call-chain closure found the producer supplies a finalized typed `ServerNotification`; the thread-scoped analytics clone is a distinct sink and remains. `OutgoingMessageSender::send_server_notification_to_connections` only borrows the notification for tracing, then previously cloned it into `OutgoingMessage` even though the parameter was dead. The implementation moves it directly. This send entry's full `ServerNotification` clones fall 1→0. Broadcast N-client and targeted M-client clones remain necessary for isolated writer queues, and every eligible client still performs one JSON Value projection plus one String serialization. Filtering, ordering, opt-out, slow/disconnected client, backpressure/drop/error, stdio/websocket/remote transport and persisted/display/model-visible semantics are unchanged. The same local clone in the distinct wait entry remains outside this one-candidate tranche. Fixed reviewer pre-edit and actual-diff reviews PASSed. Owner isolated-target validation passed 20 outgoing-message tests, 10 transport tests, debug app-server build and commit diff check; only the existing macOS linker warning remained. Canonical independently reran 20 outgoing-message tests, 10 transport tests and the debug app-server build in a separate cold target; all passed with only the same linker warning. Generated Cargo.lock ordering noise was restored and diff check passed.
  delivery: Installed in Runtime Capsule `sha256:909821376a9e360cb7df28b071521fe1c3e78ceff1a4dfd628c1ee908151a71f` from source `380ed6e5c`; restart `call_3a848d2e473c4edeb813638d143e221c` committed active.
  commit: owner `8d2565e0c5c197dfeb668b969b1095c75d64996b`; canonical merge `dcd27db0ac`

- id: performance-239-command-output-chunk-ownership-audit
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_backend_performance_optimization
  depends_on: canonical main `5003d03dd`; independent of installed durable-write and model-service optimizations
  files: command-service/process stdout-stderr chunk read, typed command output event construction, pending/display handoff and direct tests only
  base_commit: 5003d03dd
  status: installed_effective
  objective: Identify at most one repeated full-chunk byte clone, UTF-8/lossy conversion or byte-identical owned string projection within one command output delivery after the chunk's final framing/truncation; otherwise return NO-GO.
  design_intent: Remove one O(chunk-size) cost at an existing ownership boundary without changing the bytes or text visible to any consumer.
  problem_model: Raw capture, bounded buffering, terminal/display text and model-visible pending input may intentionally require different representations. A candidate exists only when the same finalized chunk is copied or decoded more than once for the same encoding/consumer contract in one delivery.
  invariants: stdout/stderr identity, chunk order and boundaries, UTF-8 replacement behavior, ANSI/raw bytes policy, truncation/tail limits, command exit ordering, pending-input wake, persisted/display/model-visible content, cancellation and retry remain exact.
  forbidden_paths: No buffering/coalescing timing change, no stream merge, no truncation limit change, no lossy/raw policy change, no event/schema/wire change, no lifecycle or poll_event work, no cross-chunk cache, no shared mutable buffer across awaits or wall-clock-only claim.
  go_gate: GO requires complete reader→event→consumer closure, proof of final framing point and identical repeated work, exact before/after clone/conversion/allocation counts, simplest sufficient existing-boundary move/borrow/reuse, fixed reviewer pre-edit PASS and focused stdout/stderr, split multibyte, invalid UTF-8, truncation, interleaving and exit-order coverage.
  next_action: Complete. Preserve command output framing, transcript ownership and notification ordering.
  validation: Ownership closure found the finalized raw chunk was cloned into the typed delta event even when no background notification could consume the original. The one-file implementation moves the original Vec into `ExecCommandOutputDeltaEvent` and creates a retained clone only when `generates_notification` is true. Non-notification full-chunk Vec clones fall 2→1; the notification path remains unchanged. Transcript ownership, incremental UTF-8 decoding, event contents, emit-before-notification, flush-before-wake, truncation and exit ordering remain exact. The fixed reviewer initially found that moving conditional allocation ahead of event field evaluation changed timestamp/allocation order; the owner corrected the sequence to call-id allocation, process-id allocation, timestamp read, conditional notification clone, then event construction/move, and the reviewer PASSed the final diff. Owner validation passed 26 `command-service` unified-exec tests, debug app-server build and commit diff check; only existing linker/future-incompat warnings remained. Canonical reran the unified-exec suite successfully (26 passed), built the debug app-server successfully with the same linker/future-incompat warnings, restored generated Cargo.lock ordering noise and passed diff check.
  delivery: Installed in Runtime Capsule `sha256:909821376a9e360cb7df28b071521fe1c3e78ceff1a4dfd628c1ee908151a71f` from source `380ed6e5c`; restart `call_3a848d2e473c4edeb813638d143e221c` committed active.
  commit: owner `114daafddae66b378c060115b1a293bf3100f32a`; canonical merge `0ac83b774d`

- id: performance-238-post-append-metadata-pass-audit
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_backend_performance_discovery
  depends_on: canonical main `37d70fd79`; follows performance-237 NO-GO but remains strictly after the JSONL success barrier
  files: LiveThread post-append metadata relevance classification, `ThreadMetadataSync` observation loop and direct tests only
  base_commit: 37d70fd79
  status: installed_effective
  objective: Identify whether the post-JSONL-success metadata relevance `.any()` scan and subsequent stateful observation scan can be fused into one existing observer-owned traversal without changing irrelevant-item touch/coalescing semantics; otherwise return NO-GO.
  design_intent: Remove only a duplicate successful-append traversal, keeping all metadata mutation and clock reads after the durability barrier.
  problem_model: Metadata-affecting appends currently scan until the first relevant item, then the observer scans the complete item slice; all-irrelevant appends scan once and take a distinct touch/coalescing path. A candidate must preserve both branches and every state transition while letting one observer report whether it handled relevant facts.
  invariants: JSONL-before-metadata barrier, relevant classifiers, item order/precedence, seen/defer/root-mode/pending/generation transitions, `Utc::now` and `Instant::now` timing, irrelevant touch coalescing, SQLite retry, failure/no-observation, replay and cancellation remain exact.
  forbidden_paths: No pre-append derive, no retained-payload change from performance-237, no new state/API outside the private observer boundary, no extra full traversal, no changed clock count/timing, no merged relevant/irrelevant semantics, no schema/recovery refactor or wall-clock-only claim.
  go_gate: GO requires exact classifier/observer closure, before/after worst/common-case traversal counts, proof the observer can return the existing relevance fact during its one pass, fixed reviewer pre-edit PASS and focused all-irrelevant, first/middle/last relevant, mixed precedence, clocks/coalescing, failure and retry coverage.
  next_action: Complete. Preserve post-success clock placement and relevant/irrelevant observer semantics.
  validation: Classifier/observer closure showed the independent `.any()` stops at the first metadata-relevant item and the observer then revisits the complete slice. The private helper now classifies until first relevance, reads `Utc::now` at the same point before any item mutation, processes that item and the complete suffix in original order, and returns both patch and relevance. All-irrelevant appends still perform one complete classifier pass and call the unchanged `thread_updated_at_touch`; resume history still returns a default patch for a nonempty all-irrelevant slice and ignores the relevance bit. For n items with first relevant index k, cross-loop visits fall n+k→n; first/middle/last relevant become n+1/n+k/2n→n, while all-irrelevant remains n. Classifier calls, clone/allocation and retained Vec counts are unchanged. Fixed reviewer pre-edit and actual-diff reviews PASSed, including mismatched SessionMeta, ID guard, clock placement and pending/generation semantics. Metadata-sync tests passed 15, focused metadata failure/precedence test passed 1, and full thread-store compiled with 108 passing plus the independently proven pre-existing metadata assertion failure. Canonical reran 15 + 1 focused tests successfully; diff check passed and Cargo.lock noise was restored.
  delivery: Installed in Runtime Capsule `sha256:5c41d01d54adcc3e3eacb64965d8149336fcf4114fe6e54fe72b6d6f0eb748ed` from source `23064d415`; restart `call_985c7f329b2c495a9cba75744c21c974` committed active.
  commit: owner `5ae46af12`; canonical merge `09f183249`

- id: performance-237-post-append-metadata-retention-audit
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_backend_performance_discovery
  depends_on: canonical main `27e63a117`; follows merged performance-236 in the same append ownership chain
  files: LiveThread canonical append caller, existing metadata observation/patch derivation and direct durability tests only
  base_commit: 27e63a117
  status: no_go_complete
  objective: Determine whether the full canonical item Vec retained across JSONL append solely for post-success metadata observation can be replaced by an already-existing lightweight pure metadata projection, eliminating one deep clone without changing the success barrier; otherwise return NO-GO.
  design_intent: Preserve “JSONL append/flush succeeds before metadata state changes” while retaining only the minimum immutable facts needed after that barrier.
  problem_model: Performance-236 removed the recorder's same-sink clone. A separate LiveThread clone remains because store ownership consumes one Vec while metadata observation occurs only after success. A candidate exists only if the exact post-success effect can be derived synchronously and purely before the await using an existing patch/value type, then applied unchanged after success.
  invariants: Canonical filtering/order, JSONL-before-metadata barrier, state DB patch contents and precedence, timestamp semantics, item-derived title/preview/skills/status facts, failure/no-observation behavior, retry/idempotency, replay and cancellation remain exact.
  forbidden_paths: No new durable/intermediate state or API, no metadata apply before JSONL success, no changed timestamp/clock observation, no dropped item-derived fact, no second item traversal hidden elsewhere, no schema/format/recovery change, no cross-append cache or broad metadata refactor.
  go_gate: GO requires complete derivation/apply call-chain closure, proof the projection is pure and time-independent or exact preservation of clock semantics, exact before/after item clone and traversal counts, an existing lightweight value owner, fixed reviewer pre-edit PASS and focused multi-item precedence plus JSONL failure/no-observation/retry/replay coverage.
  next_action: Close without source edits, tests, build or commit. Any future prepared-metadata contract requires a separate concurrency/generation design tranche.
  validation: Read-only closure found no existing lightweight pure prepared value. `ThreadMetadataPatch` is only a carrier; live derivation is stateful inside `ThreadMetadataSync::observe_appended_items` / `observe_items_with_update`. Only after JSONL success does it mutate seen/defer state, merge the pending patch, increment generation and read `Utc::now` / `Instant::now`; SQLite failure then relies on those committed pending facts for retry and first-fact precedence. Session, turn context, user message, token, goal, skills and run-config items all have distinct projections. Pre-observation would violate zero metadata effects on JSONL failure and change clock semantics; cloning/snapshotting sync state or adding a prepared/commit contract would add forbidden state/API and concurrency/lost-update risk; reimplementing pure facts duplicates the full rule set. Fixed reviewer independently PASSed NO-GO. No source edits, tests, build or commit; dev tracked worktree remained clean at `49e43ace3`.
  commit: none

- id: performance-236-durable-append-payload-audit
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_backend_performance_discovery
  depends_on: canonical main `ec27dd7a6`; independent of installed listing and model-service optimizations
  files: thread-store/live rollout single-item append serialization, JSONL/state DB persistence handoff and direct tests only
  base_commit: ec27dd7a6
  status: installed_effective
  objective: Identify at most one repeated full-item serialization, deep clone or byte-identical owned payload projection within one durable append after the item's final semantic mutation; otherwise return NO-GO.
  design_intent: Remove one measurable O(item-size) cost at an existing ownership boundary while preserving every durable copy and its exact ordering.
  problem_model: JSONL and state DB may intentionally persist different representations or require independent ownership. A candidate exists only if identical final item facts are serialized or copied more than once for the same sink/format within one append, not merely because two durability authorities both record the event.
  invariants: Append ordering, JSONL bytes/format, state DB projection, fsync/flush/transaction barriers, failure and partial-write semantics, retry/idempotency, reload/replay, cancellation and typed history remain exact.
  forbidden_paths: No removal/reordering of a durable sink, no schema/wire/format change, no deferred/batched write, no cross-item/append cache, no weakened flush/fsync/transaction, no shared mutable buffer across awaits, no recovery/state-machine change or wall-clock-only claim.
  go_gate: GO requires a reachable production append chain, proof of the final semantic mutation and identical repeated work, exact before/after serialization/allocation counts, full error/durability/lifetime closure, the simplest sufficient existing-boundary edit, fixed reviewer pre-edit PASS and focused success plus each-sink-failure/replay coverage.
  next_action: Complete. Preserve JSONL-before-metadata and queue retry ownership semantics.
  validation: Ownership closure found final filtered/sanitized `persisted_rollout_items` already becomes an owned Vec. LiveThread retains its required canonical clone until JSONL append/flush succeeds for metadata observation, while local writer handed another owned Vec to the recorder, which cloned it again solely to enqueue the same JSONL sink/format. The implementation changes the private recorder method to consume that Vec and move it into `RolloutCmd::AddItems`; the sole production caller already owns the Vec and six direct tests mechanically pass `vec![]`. For a nonempty ordinary item, total full-item deep clones fall 3→2, post-mutation same-sink clones 1→0 and owned Vec allocations 3→2; JSON serialization/String allocation, state DB projection, queue/pending retry ownership, JSONL write/flush barrier, JSONL-before-SQLite failure order and recovery remain unchanged. Fixed reviewer pre-edit and actual-diff reviews PASSed. Focused recorder append/materialize/order/filesystem-failure/retry tests passed 3 + 1. Package-wide rollout and thread-store each retain one unrelated failing assertion. PM independently reproduced both on canonical before merging this tranche: `live_thread_observes_appended_items_into_sqlite_metadata` still reports title `\"\"` vs `\"observed append\"`, and `list_threads_search_repairs_stale_state_db_hits_before_returning` reports scan count 1 vs 0. Therefore neither failure is caused by this diff. Canonical reran the focused recorder suites with 3 + 1 passing; diff check passed and Cargo.lock noise was restored.
  delivery: Installed in Runtime Capsule `sha256:5c41d01d54adcc3e3eacb64965d8149336fcf4114fe6e54fe72b6d6f0eb748ed` from source `23064d415`; restart `call_985c7f329b2c495a9cba75744c21c974` committed active.
  commit: owner `96426815c`; canonical merge `2535e0b1b`

- id: performance-235-listing-metadata-overlay-lookup-audit
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_backend_performance_discovery
  depends_on: canonical main `7a4ef5b23`; follows installed performance-234 but targets only the non-state-only compatibility overlay branch
  files: thread-store `apply_listing_metadata_overlays`, existing state DB metadata read APIs/implementations and direct listing tests only
  base_commit: 7a4ef5b23
  status: no_go_complete
  objective: Determine whether the non-state-only listing path's per-thread state DB metadata lookups can be replaced by an already-existing batch read boundary, reducing one page from O(n) DB calls to O(1) without changing compatibility semantics; otherwise return NO-GO.
  design_intent: Reuse an existing narrow batch API only if it returns the exact needed metadata and preserves best-effort per-row overlay behavior; do not invent a new database abstraction for this tranche.
  problem_model: Rollout-backed listing gathers a page of thread IDs, then reads state DB metadata for compatibility overlays. Per-ID reads may be necessary to preserve partial failures or may be redundant if a batch owner already exists. The audit must close transaction/snapshot, ordering, missing-row, duplicate-ID and error semantics.
  invariants: Rollout listing order/filter/cursor, state DB optionality, missing rows, per-row read failure tolerance, metadata fields and precedence, legacy name merge, final ordered application, state-only fast path and no-rollout guarantee remain exact.
  forbidden_paths: No new query/API/schema/index/cache, no state-only path change, no all-history/rollout read change, no stricter all-or-nothing error behavior, no lost partial overlays, no ordering reliance on HashMap iteration, no broad listing refactor or wall-clock-only claim.
  go_gate: GO requires a reachable production path, an existing batch API with exact field/error/snapshot semantics, exact before/after DB call and page-pass counts, the simplest sufficient caller change, fixed reviewer pre-edit PASS and focused empty/single/multi-page, missing/duplicate/failure/precedence/order coverage.
  next_action: Close without source edits, tests, build or commit. Revisit only if an exact arbitrary-ID batch metadata API is intentionally added for another requirement.
  validation: Read-only API and implementation closure found no existing arbitrary-ID-set to full `ThreadMetadata` batch boundary. The current caller deduplicates IDs and performs independent `get_thread` queries; missing rows and individual SQL/row-decode failures are skipped per ID while other overlays survive, and each lookup has its own snapshot time. Existing `list_threads` cannot express the exact set and imposes filters, ordering, cursor/limit, n+1 lookahead and all-row decode success under one query snapshot; `list_thread_ids` lacks the required metadata. Concurrent per-ID reads would retain O(u) DB calls and change timing. Fixed reviewer independently PASSed NO-GO because the forbidden new-query/API constraint makes an O(1) equivalent solution impossible. No source edits, tests, build or commit; dev tracked worktree remained clean at `3ddaf0b5f`.
  commit: none

- id: performance-234-state-db-thread-list-page-audit
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_backend_performance_discovery
  depends_on: canonical main `672e39553`; independent of pending performance-232/233 and closed performance-228/231
  files: app-server `thread/list(useStateDbOnly: true)` state-DB page fetch, metadata projection, cursor ordering/live overlay and direct tests only
  base_commit: 672e39553
  status: installed_effective
  objective: Identify at most one repeated full-page collection clone, sort, scan or owned projection within one metadata-only thread-list page after state-DB fetch and before response ownership; otherwise return NO-GO.
  design_intent: Remove one measurable O(page) operation at an existing owner while retaining the state-DB-only navigation authority and exact pagination semantics.
  problem_model: Database query/order, metadata DTO projection, live lifecycle overlay and response ownership are distinct necessary stages. A candidate exists only when the same page-sized facts are copied or traversed twice for the same purpose, not when separate passes compute independent response fields.
  invariants: `useStateDbOnly: true`, no per-thread rollout fallback, filters, stable order/tie-breakers, cursor boundaries, limits, project/cwd grouping metadata, agent tree/lifecycle overlay, loaded/cold behavior, empty/error pages and wire response remain exact.
  forbidden_paths: No loaded-thread display/history projection work, persisted/live merge restoration, query/schema/index/protocol change, cache/state addition, pagination widening, unordered collection, response-field removal, broad listing rewrite or wall-clock-only claim.
  go_gate: GO requires one-page production call-chain closure, exact before/after page-sized clone/sort/pass counts, proof of ordering/cursor and live-overlay equivalence, the simplest sufficient existing-boundary edit, fixed reviewer pre-edit PASS and focused coverage for empty/single/full pages, cursor ties, filters and loaded/cold overlay.
  next_action: Complete. Preserve the state-only no-rollout and stable cursor/order boundary.
  validation: Call-chain closure confirmed the state-only SQLite path already owns filters, stable timestamp/id ordering, n+1 lookahead and cursor derivation without rollout scan/repair or in-memory sort. The selected metadata-overlay helper built an all-ID HashSet before branching even though state-only listing never consumes that set. The exact seven-line production change uses `items.is_empty()` for the equivalent early return and constructs/reserves the ID set and overlay map only for non-state-only DB overlay reads. For a nonempty state-only page, pre-legacy full-page scans fall 2→1, page-wide all-ID HashSets 1→0 and ThreadId insertions n→0; SQL/order/cursor, DTO moves/projections, missing-name scan, legacy lookup, final ordered apply and live overlays are unchanged. Fixed reviewer pre-edit and implementation reviews PASSed. Target rustfmt passed; thread-store list tests 7, state-only test 1, rollout state-only tests 2, state order/cursor/tie/filter coverage, app-server state-only tests 2 and debug app-server build all passed. Cargo.lock noise was restored. PM accepted the exact one-file diff and found no API/schema/query/index/cache/order/history or overlay semantic change. Canonical reran thread-store list/state-only, rollout no-JSONL state-only and app-server state-only integration suites plus the debug app-server build successfully; generated Cargo.lock ordering noise was restored and diff check passed.
  delivery: Installed in Runtime Capsule `sha256:d7628c1f10585381447f2cab385ddbe75010b6eddc2eb3797eb07410a13f4c20` from source `dbc98a4c4`; restart `call_47ea05a096a8491392cc16801b8c9ed0` committed active.
  commit: owner `e2519e16242822010ccbd7d34c38ced951b203f7`; canonical merge `db616ee65`

- id: performance-233-websocket-incremental-baseline-clone-audit
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_backend_performance_discovery
  depends_on: canonical main `547a28351`; follows merged performance-232 in the same private WebSocket incremental path
  files: `codex-rs/model-service/src/client/websocket.rs` incremental baseline/prefix comparison and direct tests only
  base_commit: 547a28351
  status: installed_effective
  objective: Determine whether the reusable-WebSocket incremental path can eliminate the temporary owned concatenated baseline built by cloning `previous_request.input` and `last_response.items_added`, while preserving exact suffix/source behavior; otherwise return NO-GO.
  design_intent: Compare the request prefix against the two existing borrowed baseline segments and derive the same suffix offset without allocating or copying the baseline.
  problem_model: After non-input request properties match, the current path appears to clone the full previous input and clone/append all response-added items solely to call `starts_with` and obtain the combined length. The audit must prove these vectors are immutable and live long enough, and that no downstream owner consumes the concatenated baseline.
  invariants: Full-versus-incremental selection, response item ordering/equality, empty-delta policy, exact suffix and aligned `input_sources`, mismatch traces, stale/closed/unauthorized retry, HTTP fallback, `previous_response_id`, and canonical `last_request` remain exact.
  forbidden_paths: No mutation/consumption of stored request or last response, iterator collection into another buffer, source-sidecar change, request/schema/API change, generalized abstraction, cross-attempt cache, altered retry/session state or combining with another optimization.
  go_gate: GO requires complete producer/lifetime/consumer closure, exact before/after item clone/allocation counts for matched and mismatched prefixes, a simplest sufficient borrowed segmented-prefix implementation, fixed reviewer pre-edit PASS and focused coverage across first-segment mismatch, second-segment mismatch, exact/empty delta, non-empty suffix and source alignment.
  next_action: Complete. Preserve segmented-prefix and source alignment semantics.
  validation: Producer/lifetime closure proved `previous_request.input` remains owned by `last_request`, ordered response items are moved into an owned local `LastResponse`, and both can be synchronously borrowed; the concatenated baseline had no other consumer. The implementation passes the two slices to the existing private helper, sequentially `strip_prefix` matches them, derives the same combined source offset and owns only the returned suffix/source vectors. For non-empty segments, previous-input item clones/traversal fall 1→0, response-item clones/traversal 1→0, the baseline Vec allocation 1→0 and the separate response clone allocation 1→0; final suffix/source allocations remain 1 each. Fixed reviewer pre-edit PASSed GO and implementation/final-test reviews PASSed. Target rustfmt passed; focused model-service suites passed 8 incremental, 16 stale retry/fallback and 5 Responses compatibility/source-sidecar tests. Tests cover both segment mismatches and short inputs, exact empty-delta policy, non-empty suffix/source alignment, source length mismatch and an empty response segment. Cargo.lock noise was restored. PM accepted the exact one-file diff: no collection, abstraction, API/schema, retry/session, HTTP or previous-response-id change. Canonical reran the focused suites with 8 + 16 + 5 passing; generated Cargo.lock ordering noise was restored and diff check passed.
  delivery: Installed in Runtime Capsule `sha256:d7628c1f10585381447f2cab385ddbe75010b6eddc2eb3797eb07410a13f4c20` from source `dbc98a4c4`; restart `call_47ea05a096a8491392cc16801b8c9ed0` committed active.
  commit: owner `6b3cd7e985b31375901f4c9ec0b4adf6164b9eee`; canonical merge `7feb172fd`

- id: performance-232-model-request-payload-ownership-audit
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_backend_performance_discovery
  depends_on: canonical main `f99ea1c9b`; independent of installed performance-185 transport-internal TRACE serialization optimization
  files: model-service Responses request construction/compatibility projection, HTTP and WebSocket transport handoff, and direct fixtures/tests only
  base_commit: f99ea1c9b
  status: installed_effective
  objective: Identify at most one repeated full-payload clone, serialization or byte-identical owned projection of the same immutable model request within one provider attempt before transport ownership; otherwise return NO-GO.
  design_intent: Remove one measurable O(payload) preparation cost at an existing ownership boundary without changing the provider-visible request or moving work across retry attempts.
  problem_model: Prompt/tool construction and provider compatibility transforms may legitimately create distinct semantic representations. A candidate exists only if the final same-attempt payload is copied or serialized more than once after its last semantic mutation and before HTTP/WS transport takes ownership.
  invariants: Provider-visible JSON and field ordering where observable, Responses compatibility filtering/transforms, source sidecars and incremental suffix alignment, tool schemas, telemetry/redaction, HTTP/WS parity, compression, retry/idempotency, cancellation and error timing remain exact.
  forbidden_paths: No protocol/schema/provider behavior change, cross-attempt cache, retained mutable alias, hidden telemetry reduction, compatibility-transform bypass, prompt/tool rebuilding redesign, transport-client performance-185 rework, broad API abstraction or wall-clock-only claim.
  go_gate: GO requires a reachable production chain, proof of the last semantic mutation, exact before/after full-payload traversal/allocation counts for one attempt, HTTP/WS and retry ownership closure, the simplest sufficient existing-boundary edit, fixed reviewer pre-edit PASS and focused structural plus semantic coverage.
  next_action: Complete. Preserve exhaustive non-input equality and redacted mismatch trace semantics.
  validation: Owner and fixed reviewer closed the producer/transform/handoff graph. The canonical request's last semantic mutation remains the turn-session compatibility transform; HTTP ownership and every retry rebuild are unchanged. On the reusable-WebSocket incremental comparison path, two throwaway full `ResponsesApiRequest` clones used only to clear `input`/`input_sources` fell from 2 to 0. Outbound `ResponseCreateWsRequest` projection, canonical `last_request`, baseline input work, suffix/source slices, compatibility traversals, telemetry serialization, HTTP/WS serialization and retry rebuild counts remain unchanged. The private borrowed comparator exhaustively destructures every current field without `..`, ignores only input/source, and its borrowed Debug view preserves mismatch trace shape while redacting payloads. Fixed reviewer pre-edit PASSed GO, found one Debug coercion compile blocker, and PASSed the corrected implementation. Target rustfmt check passed; model-service focused suites passed 4 incremental, 16 stale retry/fallback, 5 Responses compatibility/source-sidecar and 9 HTTP/SSE tests. Package-wide stable fmt reported only pre-existing unrelated nightly formatting drift; Cargo.lock noise was restored. PM inspected the exact one-file diff and accepted the exhaustive compile-fail-on-new-field design as the simplest sufficient way to preserve equality and trace semantics without full clones. Canonical reran the same four focused suites with 4 + 16 + 5 + 9 passing; generated Cargo.lock ordering noise was restored and diff check passed.
  delivery: Installed in Runtime Capsule `sha256:d7628c1f10585381447f2cab385ddbe75010b6eddc2eb3797eb07410a13f4c20` from source `dbc98a4c4`; restart `call_47ea05a096a8491392cc16801b8c9ed0` committed active.
  commit: owner `1379f70ce53e25fcc7788ce261688523f40478d7`; canonical merge `8c646899c`

- id: performance-231-renderer-bootstrap-ipc-audit
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_frontend_app_server_performance_discovery
  depends_on: canonical main `3bc6e1bd8`; independent of the closed renderer bundle-splitting sequence
  files: root-worker renderer App/bootstrap/project/sidebar thread-loading effects, appServerClient request wrappers, and direct request-count tests only
  base_commit: 3bc6e1bd8
  status: no_go_complete
  objective: Identify at most one duplicate startup app-server request or one full-history `thread/read(include_history=true)` issued before user selection that can be removed at an existing boundary; otherwise return NO-GO.
  design_intent: Reduce deterministic startup IPC or history I/O while preserving the metadata-only navigation path and the exact restored-selected-thread behavior.
  problem_model: Projects/sidebar startup should use one metadata-only `thread/list(useStateDbOnly: true)` authority. A separate selected-thread read may be necessary only after restoration or explicit navigation. The audit must close the actual effect/callback/request chain and distinguish list metadata, selected-thread history, live snapshot/listener and retry work before classifying duplication.
  invariants: First startup with and without a restored selected thread, project grouping/sidebar navigation, project switching, selected-thread restoration, loaded/cold authority, listener ordering, lifecycle overlays, error/retry/empty behavior and request parameters remain exact.
  forbidden_paths: No cache, persisted/client state, schema/protocol/wire change, combining requests with different authorities, delaying required listener or selected-thread restoration, removing retries, broad effect rewrite, per-thread rollout fallback, eager history read, or optimization without exact request/I/O counts.
  go_gate: GO requires a reachable production chain, exact before/after request count or history-I/O count for the affected startup state, proof that both calls have the same authority and parameters or that a read is pre-selection eager, the simplest sufficient existing-boundary edit, fixed reviewer pre-edit PASS, and focused coverage for first startup, no selection, restored selection, project switch, loaded/cold and failure/retry/empty states.
  next_action: Close without source edits, tests, build or Capsule delivery. Preserve the existing metadata-list, selection and recovery authorities.
  validation: Read-only call-chain closure found one logical normal-startup metadata list using `thread/list(useStateDbOnly: true)`; further list RPCs are cursor pagination. App resolves recovery focus, remembered selection or default fallback and sets `selectedThreadId` before the selected-thread effect issues `thread/read(includeTurns: true)`; empty/safe-entry states issue no read. Extra refresh/read calls belong to typed durable restart recovery, launcher failure evidence, explicit navigation, reconnect hydration or bounded conversation-epoch retry and therefore have distinct temporal/recovery authority. App-server list authority is state-DB metadata plus live overlay without rollout fallback, while read authority is a loaded live display snapshot or cold persisted history. Fixed reviewer independently PASSed NO-GO: no same-parameter, same-purpose, same-authority startup duplicate and no full-history read before selection. Dev tracked worktree remained clean at `88d798104`; no tests, build or commit were needed.
  commit: none

- id: performance-230-renderer-secondary-bundle-audit
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_frontend_performance_discovery
  depends_on: canonical main `f22e8ea1f`; follows performance-229 and must use its post-Settings entry as baseline
  files: root-worker renderer entry/import graph, at most one remaining secondary-only subtree and direct tests
  base_commit: f22e8ea1f
  status: no_go_complete
  objective: Identify at most one additional secondary-only eager subtree whose existing-boundary lazy loading reduces the post-229 initial entry by at least roughly 10 KiB gzip; otherwise return NO-GO and stop this bundle-splitting sequence.
  design_intent: Capture only another material startup win, not fragment the renderer into speculative micro-chunks.
  invariants: Startup shell, global providers/listeners/shortcuts, conversation/sidebar, routing, all open/close/reopen flows, overlay/error/accessibility semantics, preload/IPC security and existing dynamic chunks remain exact.
  forbidden_paths: No Settings rework, manualChunks, dependency/version/config change, global provider/listener deferral, new loading UI/state, prefetch/cache, feature removal, duplicate paths, candidate below the materiality threshold, or more than one new boundary.
  go_gate: GO requires current post-229 production manifest/import evidence, secondary-only reachability, at least ~10 KiB gzip entry reduction with unchanged existing chunks/CSS, an existing safe lazy/error boundary, fixed reviewer pre-edit PASS and focused interaction coverage.
  next_action: Close without implementation/tests and stop this bundle-splitting sequence. Deliver performance-229, then select a different optimization domain.
  validation: Post-229 Vite 7.3.3 baseline is entry 676,593 raw / 203,627 gzip with Settings, RightPanel and xterm already dynamic. Source-neutral single-boundary comparisons found BrowserPanel would reduce entry by only 24,051 raw / 6,549 gzip while adding a 24,170 / 7,650 chunk and slightly growing RightPanel; TerminalPanel would reduce only 18,623 / 5,527 gzip while adding an 18,596 / 6,419 chunk. Both miss the materiality threshold. SelfCommandDialog shares eager global shortcut/submit helpers; shell/conversation/providers/listeners are startup-owned. Combining Browser and Terminal would violate the one-boundary gate and manufacture micro-chunks. Fixed reviewer agreed with NO-GO and the stop decision. No source edits, tests or commits; tracked worktree remained clean.
  commit: none

- id: performance-229-renderer-entry-bundle-audit
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_frontend_performance_discovery
  depends_on: canonical main `0cac3cfcc`; independent of installed code-health-226 and closed snapshot audits
  files: root-worker renderer entry/import graph, Vite production bundle evidence, at most one secondary-surface lazy boundary and direct tests
  base_commit: 0cac3cfcc
  status: installed_effective
  objective: Identify at most one large module or subtree that is eagerly included in the initial renderer entry but only required after opening a secondary surface; otherwise return NO-GO.
  design_intent: Reduce initial renderer parse/download work through an existing product boundary, without changing visible behavior or inventing loading state.
  invariants: Initial conversation/sidebar availability, routing, RightPanel/Terminal/Browser behavior, keyboard shortcuts, errors, accessibility, preload/IPC security and production chunk loading remain exact.
  forbidden_paths: No arbitrary manualChunks reshuffle, dependency/version change, preload/main/IPC change, new loading UI/state machine, feature removal, duplicate component path, speculative micro-chunking, source-map-only estimate or wall-clock-only claim.
  go_gate: GO requires production bundle/import-graph evidence, a reachable secondary-only module, exact before/after initial-entry byte/module ownership, an existing Suspense/loading/error boundary or proof none is needed, and focused interaction plus production-build coverage. Fixed reviewer pre-edit PASS is required.
  next_action: Complete. The follow-up audit found no other material single lazy boundary; stop this bundle-splitting sequence.
  validation: Baseline Vite 7.3.3 production build contains 412 modules: entry 737,652 raw / 223,662 gzip. The sole candidate chain was `index.html -> main.tsx -> App.tsx -> SettingsPanel.tsx -> qrcode + account/config/android helpers`; the panel and helpers have no other production owner and default Settings is closed. The one-file implementation replaces the static named import with `React.lazy` named-to-default mapping and wraps only the existing open gate in `Suspense fallback={null}`. Production manifest proves `SettingsPanel.tsx` is now a dynamic import. Entry fell to 676,593 raw / 203,627 gzip, reducing 61,059 raw / 20,035 gzip; the new Settings chunk is 60,948 / 19,837, while RightPanel, xterm, addon-fit and CSS bytes are unchanged. Source-boundary assertions and 43/43 direct App/Settings/Panels tests passed; production build and diff check passed. Full TypeScript/test suites retain documented unrelated baseline failures and were not claimed green. Formatter-only churn was precisely restored. Fixed reviewer pre-edit, actual-diff and post-validation reviews passed; PM accepted the exact single-file diff.
  delivery: Complete Runtime Capsule `sha256:816efe321f67aced1cb8edebce1cc895bcff647ccd618ca1acb867da1e672798` from canonical source `43bc9f970ec32d8bb72a005df11a1ec8af4ce6fd` passed schema-v2/293-entry verification, renderer chunk identity, darwin arm64 entrypoint/app-server/helper checks, cooperative supervision contract and deep strict codesign. Restart `call_2dd0f5eec1b44c00b1ce9676c5669e70` completed `committed_active`; control revision `350278` reports matching external current/active/payload release, running payload PID/PGID `94228`, app-server PID `94232`, previous release `e39cc8da…851f`, and null pending/failure. Installed Electron CDP attached to the new artifact with Electron 37.10.3; Settings was initially absent, opened successfully, unmounted on close and reopened, with zero console errors/warnings.
  commit: owner `4c736c814`; canonical merge `6c09a61e5`

- id: performance-228-loaded-thread-projection-pass-audit
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_performance_discovery
  depends_on: canonical main `8afee14c1`; includes installed code-health-226 projection boundary
  files: `project_thread_from_runtime_snapshots`, its rollout-item projection/stat/subscription helpers, authoritative callers and direct tests only
  base_commit: 8afee14c1
  status: no_go_complete
  objective: Identify at most one avoidable full `RolloutItem` history pass or payload-sized clone within one loaded-thread projection; otherwise return NO-GO.
  design_intent: Reduce measurable O(history) projection work only when an existing owner can absorb it without coupling independent display semantics or adding state.
  invariants: Thread stats, display turns, active commands, subscription baseline/suffix replay, ordering, filtering, token/context usage, presentation, loaded/cold routing and single-snapshot consistency remain exact.
  forbidden_paths: No persisted/live merge restoration, cache/index/state/schema addition, second runtime read, raw marker parsing, broad projection rewrite, cross-request memoization, changed helper ownership without net pass reduction, or wall-clock-only claim.
  go_gate: GO requires a reachable production path, an exact before/after pass/clone count, complete helper/caller closure, the simplest sufficient existing-boundary edit, and focused structural plus semantic coverage. Fixed reviewer pre-edit PASS is required.
  next_action: Close without implementation, tests or build. Revisit only if the projection contract is intentionally widened to return typed stats alongside turns.
  validation: Read-only call-graph and complexity closure found one stats 1×n full pass, one display-filter 1×n pass plus O(m) retained-item clones, subsequent projected-turn/item scans, and a distinct 1×s subscription suffix pass. Folding compaction counting into display filtering would require widening private return contracts or side effects across start/ops/support callers while retaining manifest max and legacy Compact insertion ordering; this adds branch/metadata coupling for one cheap pass. Removing retained payload clones requires a broad borrowed/streamed cross-crate projection redesign. Subscription and active-command work are not duplicate full-history passes. Fixed reviewer agreed with NO-GO and found no blocker. Tracked worktree and Cargo.lock remained clean; no Rust/Cargo commands ran.
  commit: none

- id: code-health-227-live-usage-snapshot-audit
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_dto_and_mode_discovery
  depends_on: canonical main `d39bc2f86`; independent of pending Capsule delivery for code-health-226
  files: `LiveThreadUsageSnapshot`, `LiveThreadContextUsageMode`, authoritative native/external producers, app-server usage replay consumers and direct fixtures/tests
  base_commit: d39bc2f86
  status: no_go_complete
  objective: Identify at most one field, mode branch, clone or wrapper in the live usage copied-read boundary that is redundant or strictly derivable from the same atomic snapshot; otherwise return NO-GO.
  design_intent: Preserve a single authoritative usage read while removing only duplicated representation or work with a measurable boundary simplification.
  invariants: Token usage, context usage, Include/Exclude/IncludeIfTokenUsagePresent semantics, loaded/cold replay routing, warning/default behavior and single-snapshot consistency remain exact.
  forbidden_paths: No split token/context reads, persisted/live merge restoration, protocol/wire change, history scan, cache/state/helper addition, lifecycle change, semantic inference across different snapshots, or broad replay refactor.
  go_gate: GO requires a reachable production path, complete producer/consumer closure, same-snapshot derivation or objectively duplicated work, a simpler existing-boundary implementation, and focused coverage for all three context modes plus missing/present token/context combinations. Fixed reviewer pre-edit PASS is required.
  next_action: Close without implementation, tests or build. Preserve this boundary unless its public contract or ownership model changes.
  validation: Read-only producer/consumer closure found no redundant field, mode or clone. `token_usage` and `context_usage` are independently produced and consumed. `Exclude`, `Include` and `IncludeIfTokenUsagePresent` preserve distinct output shapes and context-build costs; the latter remains part of the public runtime contract even without a current direct production selector. Native usage is read once under the session state lock; app-server replay separately owns persisted/live/legacy fallback policy. Removing clones would change multi-consumer ownership or cause repeated reads. External records intentionally lack usage state and flow through the existing typed failure plus best-effort warn/default path. Fixed reviewer agreed with NO-GO and found no blocker. Tracked worktree remained clean; no Rust/Cargo commands ran.
  commit: none

- id: code-health-226-live-display-snapshot-field-audit
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_dto_field_discovery
  depends_on: canonical main `2f968e1db`; independent of completed presentation audit
  files: `LiveThreadDisplaySnapshot`, authoritative live producers, app-server consumers/projection and direct fixtures/tests
  base_commit: 2f968e1db
  status: installed_effective
  objective: Delete the redundant `LiveThreadDisplaySnapshot::active_subscriptions` Vec and recover its baseline by O(1) borrowing `items[cutover - 1]`.
  design_intent: Remove only a fact with no production use or O(1) exact derivation from the same snapshot, without repeated history, usage or subscription reads.
  invariants: Ordered items, token/context usage, active-subscription replay cutover, presentation and loaded-thread single-snapshot consistency remain exact.
  forbidden_paths: No persisted/wire/subscription schema change, multi-read split, raw-marker reconstruction, helper/state addition, presentation subfield change, or persisted/live merge restoration.
  next_action: Complete. Preserve the same-snapshot baseline/cutover invariant in future display changes.
  validation: Both native and external producers still locate the last subscription-bearing SessionMeta in the same ordered items and retain the exact index+1 cutover, but no longer clone its subscriptions Vec. The sole production consumer borrows the exact baseline from `items[cutover - 1]` and replays only `items[cutover..]`; malformed baseline metadata yields an empty baseline without replaying the prefix. No production helper/state, extra history scan/read or schema change was added. Focused projection tests cover non-empty baseline, prefix suppression, suffix subscribe/unsubscribe, no baseline, and malformed baseline. `thread-service-api` tests passed 6/6; three focused app-server tests passed; filtered thread-service producer tests, thread-service check, debug app-server build and diff check passed. Cargo.lock ordering noise was precisely restored. Fixed reviewer actual-diff and post-validation reviews passed. PM exact-scope acceptance found only the four approved files.
  delivery: Complete Runtime Capsule `sha256:e39cc8da5be96fa863683d152e5a0ee30059f83528739e50ab1d41d95258851f` from canonical source `7bace2dbce04fc585af33e49004387cf0107f5a0` passed schema-v2/293-entry verification, darwin arm64 entrypoint/app-server/helper checks, cooperative supervision contract and deep strict codesign. Restart `call_7e6a407551664700953815b8e20f7654` completed `committed_active`; control revision `349936` reports matching external current/active/payload release, running payload PID/PGID `86783`, app-server PID `86795`, previous release `b07cf888…151b2`, and null pending/failure.
  commit: owner `e8068d4d58`; canonical merge `ef8fa6484`

- id: code-health-225-live-presentation-snapshot-field-audit
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_dto_field_discovery
  depends_on: canonical main `727c82980`; independent of completed live identity audit
  files: `LiveThreadPresentationSnapshot`, all native/external producers and mutators, production display/listing/read consumers and direct fixtures/tests
  base_commit: 727c82980
  status: completed_read_only_no_go
  objective: Select at most one dead or strictly redundant live presentation field for deletion, or return NO-GO.
  design_intent: Remove only a copied presentation fact with no production use or exact same-snapshot derivation, without reintroducing persisted-history/config reads.
  invariants: Name updates, preview, timestamps, fork ancestry, CLI/git metadata, skills projection, reload, listing and live display behavior remain exact.
  forbidden_paths: No persisted rollout/Thread/wire schema change, helper/facade/state addition, test-only shuffle, full display/history authority rewrite, or persisted/live merge restoration.
  next_action: None. Preserve all eight presentation fields; remove this item from Active Work on the next progress refresh.
  validation: Stored, native bootstrap and external registration producers initialize the eight fields; native/external append, rollback/retraction, metadata/name and skill updates maintain them. Every field is read by the wire-facing Thread projection, while fork/name also gate trusted recovery and skills synchronize native session state. Preview and skills are rollback-aware cached facts whose removal would require repeated item scans and duplicated state logic; the remaining metadata cannot be reconstructed from other snapshot fields without persisted/config reads. Fixed reviewer PASSed the NO-GO. No edits/tests/build/format were performed; tracked dev remained clean at `727c82980` except existing untracked artifacts and diff check was clean.
  commit: none

- id: code-health-224-live-identity-snapshot-audit
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_dto_boundary_discovery
  depends_on: canonical main `5eff1b82b`; independent of completed config snapshot audit
  files: `LiveThreadInfo`, `LiveThreadSnapshot`, native/external producers, all production readers and direct fixtures/mocks
  base_commit: 5eff1b82b
  status: completed_read_only_no_go
  objective: Select at most one dead/redundant live identity field or wrapper deletion with net simplification, or return NO-GO.
  design_intent: Preserve the lightweight identity/config snapshot boundary and remove only a fact or wrapper whose absence does not add config/history/live-handle reads or caller churn.
  invariants: Session identity, rollout-path availability, config snapshot authority, native/external routing and listing/status/cache behavior remain exact.
  forbidden_paths: No history/config handle/store/event-stream exposure, helper/facade/schema/state addition, churn-only flattening, ThreadConfigSnapshot content change, or wire/persistence change.
  next_action: None. Preserve both DTOs and their fields; remove this item from Active Work on the next progress refresh.
  validation: Session id is authoritative from the native configured session and only external threads derive it from thread id; rollout path drives resume stale-path checks and projection. Config snapshot has many independent resume/response/listing/turn/memory/recovery consumers. The identity-only `live_thread_info` path deliberately avoids a full config snapshot read, while the combined snapshot provides one owner lookup and consistent identity+config facts. Flattening or splitting changes many trait-object consumers/mocks without reducing packing or clones and can add lookups or weaken observation consistency. Fixed reviewer PASSed the NO-GO. No edits/tests/build/format were performed; tracked dev remained clean at `5eff1b82b` except existing untracked artifacts and diff check was clean.
  commit: none

- id: code-health-223-thread-config-snapshot-field-audit
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_dto_field_discovery
  depends_on: canonical main `a006fb17b`; independent of completed runtime-boundary work
  files: `ThreadConfigSnapshot`, all producers, production field readers and direct fixtures/tests
  base_commit: a006fb17b
  status: completed_read_only_no_go
  objective: Select at most one dead or strictly redundant copied `ThreadConfigSnapshot` field for deletion, or return NO-GO.
  design_intent: Delete only a field with no production consumer or one strictly derivable from another fact in the same snapshot with real net simplification.
  invariants: Model/provider/service-tier, approvals, permission profiles, cwd/workspace roots, ephemeral, reasoning/personality, session/thread source, root-agent metadata and root execution provider identity remain exact.
  forbidden_paths: No real Config/SessionConfiguration/TurnContext, persistence or wire change; no helper/facade/schema/state addition, test-only shuffle, or native/external/root-classification change.
  next_action: None. Preserve all 16 fields; remove this item from Active Work on the next progress refresh.
  validation: Both production producers (native SessionConfiguration and external live snapshot) populate all 16 fields. Every field has an independent production reader across resume validation, response projection, provider/memory routing, sandbox/permission handling, MCP/project roots, listing/history gates, live metadata projection or root classification. Active permission is not derivable from permission profile, workspace roots are not derivable from cwd, explicit root path/role cannot be reconstructed from their fallback source, and thread source differs from session source. Removing any field would break a consumer or force a new Config/persisted/concrete-runtime dependency. Fixed reviewer PASSed the NO-GO. No edits/tests/build/format were performed; tracked dev remained clean at `a006fb17b` except existing untracked artifacts and diff check was clean.
  commit: none

- id: code-health-222-conversation-recovery-runtime-audit
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_boundary_discovery
  depends_on: canonical main `a2718b26b`; independent of merged code-health-221
  files: `LiveThreadConversationRuntime`, `LiveThreadClientRecoveryRuntime`, their implementations/delegates, production callers and direct mocks/tests
  base_commit: a2718b26b
  status: installed_effective
  objective: Delete `LiveThreadConversationRuntime` and preserve its exact live async-input behavior as a `ThreadService` inherent method; retain `LiveThreadClientRecoveryRuntime`.
  design_intent: Remove a single-method forwarding surface only if consumers already own the concrete service and no trait-object/mock/provider-neutral contract depends on it.
  invariants: Conversation append remains live async input capable of pending work; client recovery remains a typed durable persisted/published fact with duplicate false semantics; lookup/error/order/history behavior remains exact.
  forbidden_paths: No ResponseItem/Event/schema or recovery-state-machine change, history injection substitution, fabricated recovery, concrete handle exposure, helper/facade/state addition, or merging of the two authorities.
  next_action: Complete. Remove from Active Work on the next progress refresh.
  validation: Conversation had one State implementation, one pure ThreadService delegate and one production caller whose receiver was already concrete ThreadService; the upper `FileSubscriptionThreadHost` injection boundary remains unchanged. The accepted inherent method preserves `get_thread().await? -> append_message().await`, including submission id, restart permit, pending-input/pending-work and model-visible history behavior. ClientRecovery remains a real `Arc<dyn ...>` durable authority. Fixed reviewer PASSed pre-edit, actual-diff and post-validation review. Target rustfmt, thread-service-api 6/6, append-message, codex-file-subscription and native/missing-thread focused tests, `cargo check -p thread-service`, debug app-server build and diff check passed; Cargo.lock churn was restored. PM accepted the exact three-file +9/-38 diff and merged through Git.
  commit: owner `7570cbe4eaea60c76e015afa5e2b1e223f68794c`; canonical merge `62cb21bc37`
  delivery: Batched with code-health-221 in Runtime Capsule `sha256:b07cf8882115062f2f3a0c00bb21dea32e0d6fde2ccd555decfc13f4d57151b2` from canonical `f6e40042d1481238e4d195c157c6e8add46a9799`; schema v2 / 293 entries, release identity, entry hashes, supervision contract and deep strict codesign passed. Restart `call_7780aae8cdc4467a80ba4bf1e8f735ba` completed `committed_active`; control revision `349495` reports running payload/app-server `80148`/`80188`, previous release `e1462776…943a0`, and null pending/failure.

- id: code-health-221-small-live-runtime-boundary-audit
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_boundary_discovery
  depends_on: canonical main `4465ca2d6`; independent of completed activity snapshot work
  files: `LiveThreadTerminalRuntime`, `LiveThreadPresentationRuntime`, `LiveThreadStateRuntimeSource`, their implementations, production callers and direct mocks/tests
  base_commit: 4465ca2d6
  status: installed_effective
  objective: Delete the single-method `LiveThreadTerminalRuntime` trait and preserve its exact behavior as a `ThreadService` inherent async method.
  design_intent: Distinguish redundant forwarding from necessary narrow authority. GO must reduce API, clone or lookup complexity without exposing concrete thread/session/state ownership.
  invariants: Terminal update ordering/errors, live-name reads without persisted-history loading, and optional/disabled state-db capability semantics remain exact.
  forbidden_paths: No concrete `ThreadServiceState`/Session dependency at callers, helper/facade/extension trait/schema/state addition, authority merging, full display snapshot substitution for name lookup, or disabled-state-db panic.
  next_action: Complete. Remove from Active Work on the next progress refresh.
  validation: The terminal trait had one `ThreadServiceState` implementation, one pure `ThreadService` delegate, one production caller already holding `Arc<ThreadService>`, no mocks/generic/trait-object consumers, and one object-safety placeholder. The accepted inherent method preserves the exact native lookup, preferred-size write and error ordering; the app-server caller text is unchanged except for its removed trait import. Presentation and StateRuntimeSource remain intact for their distinct authority/consumer contracts. Fixed reviewer PASSed pre-edit, actual-diff and post-validation review. Target rustfmt, thread-service-api 6/6, focused native lookup/missing-thread and terminal-size consumer tests, `cargo check -p thread-service`, debug app-server build and diff check passed; Cargo.lock churn was restored. PM accepted the exact three-file +10/-34 diff and merged through Git.
  commit: owner `6606a4c09f69e9dec1451170c31aa2a3bd5853e7`; canonical merge `d70ac3b8a0`
  delivery: Batched with code-health-222 in Runtime Capsule `sha256:b07cf8882115062f2f3a0c00bb21dea32e0d6fde2ccd555decfc13f4d57151b2` from canonical `f6e40042d1481238e4d195c157c6e8add46a9799`; schema v2 / 293 entries, release identity, entry hashes, supervision contract and deep strict codesign passed. Restart `call_7780aae8cdc4467a80ba4bf1e8f735ba` completed `committed_active`; control revision `349495` reports running payload/app-server `80148`/`80188`, previous release `e1462776…943a0`, and null pending/failure.

- id: code-health-220-live-activity-snapshot-adjacent-audit
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_boundary_discovery
  depends_on: canonical main `793e7c924`; follows code-health-219 but excludes its separate external/status failing test
  files: `LiveThreadActivitySnapshot` remaining four fields, sole producer, two agent/control consumers and direct tests
  base_commit: 793e7c924
  status: installed_effective
  objective: Delete the duplicate `LiveThreadActivitySnapshot::thread_found` fact while preserving the higher-level lifecycle input and state machine.
  design_intent: Map each field's producer variation and consumer decision role. GO only when removal avoids duplicate lookup/lock/await work and reduces production surface without moving complexity.
  invariants: Agent lifecycle normalization, thread-found semantics, active-turn/status reads, active event subscription liveness, native/external routing and async observation order remain exact.
  forbidden_paths: No agent-runtime state-machine change, helper/facade/schema/state addition, async-read reordering, presentation/display/history expansion, or repair of the separate external-without-manager status inconsistency.
  next_action: Complete. Remove from Active Work on the next progress refresh.
  validation: The sole producer always emits lookup failure as `status: None` and success as `status: Some(thread.agent_status().await)`, so `thread_found == status.is_some()` for every production snapshot. Both consumers already hold the same snapshot after external and weak-manager routing; the accepted diff derives the higher-level fact from status without adding lookup, lock or await. Remaining subscription count, active-turn flag, status and the aggregation method retain independent semantics. Fixed reviewer PASSed pre-edit, actual-diff and post-validation review. Target rustfmt, thread-service-api 6/6, two agent-runtime lifecycle tests, three focused thread-service lifecycle tests, `cargo check -p thread-service`, debug app-server build and diff check passed; Cargo.lock churn was restored. PM accepted the exact three-file +3/-5 diff and merged through Git.
  commit: owner `c759f2e2aa488d255f52cb9381387dcf46decf8b`; canonical merge `6e76a48c00`
  delivery: Batched with code-health-219 in Runtime Capsule `sha256:e14627768703e0e6cb5664b7ee5231408728d80e26e3162d5dc47acff3b943a0` from canonical `f81c54c108294a876e247fb6308168e95feda3cd`; schema v2 / 293 entries, release identity, entry hashes, cooperative supervision contract and deep strict codesign passed. Restart `call_7fdc694dbb4f47c3bd24156a61bd38d3` completed `committed_active`; control revision `349056` reports running payload/app-server `74759`/`74764`, previous release `8775494b…04d6`, and null pending/failure.

- id: code-health-219-narrow-live-runtime-candidate-selection
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_candidate_selection
  depends_on: canonical main `13ecd5229`; independent of dev-2/dev-3 unmerged work
  files: one not-yet-audited narrow `LiveThread*` runtime trait, its direct implementation, production callers and mocks/tests; exact target pending selection
  base_commit: 13ecd5229
  status: installed_effective
  objective: Remove the invariant `LiveThreadActivitySnapshot::manager_available` field while preserving the activity method and the agent-runtime lifecycle inputs/state machine.
  design_intent: Require an exact caller/implementation/mock matrix and favorable before/after complexity before any edit. Prefer a real production boundary reduction; do not manufacture a tranche by moving test helpers or spreading parameters across callers.
  invariants: Existing native/external routing, error propagation, ordering, async-input behavior, model-visible history and lifecycle semantics remain exact.
  forbidden_paths: No helper/facade/extension trait, schema or state addition; no mechanical rename, broad protocol/state-machine rewrite, test-only API shuffle, or reopening Inspection/Turn/Command/Goal/Usage/Feedback-session-source/Memory-token-usage conclusions.
  next_action: Complete. Remove from Active Work on the next progress refresh.
  validation: Pre-edit matrix found the sole `ThreadServiceState` implementation hard-coded the field true for both native found/missing snapshots. Both production callers first route external threads and require successful `Weak` manager upgrade; upgrade failure remains the authority for manager unavailable. The accepted three-file diff deletes the DTO field and two producer assignments, and maps the successful native caller directly to true; agent-runtime inputs/state machine, external routing and all other snapshot fields are untouched. Fixed reviewer PASSed pre-edit, actual-diff and post-validation review. Target rustfmt passed; thread-service-api 6/6, two focused agent-runtime lifecycle tests and three focused thread-service lifecycle tests passed; `cargo check -p thread-service`, debug app-server build and diff check passed. `get_status_returns_external_agent_status_without_manager` separately fails expected Running versus actual NotFound before reaching the snapshot path because manager upgrade failure returns unavailable; this pre-existing external/status inconsistency is explicitly outside this tranche. PM accepted the exact 3-file, +1/-4 diff and merged it through Git.
  commit: owner `2ff6a7cfac4bc7834cb108961930c6d1e56567f5`; canonical merge `694aecceb1`
  delivery: Batched with code-health-220 in Runtime Capsule `sha256:e14627768703e0e6cb5664b7ee5231408728d80e26e3162d5dc47acff3b943a0` from canonical `f81c54c108294a876e247fb6308168e95feda3cd`; schema v2 / 293 entries, release identity, entry hashes, cooperative supervision contract and deep strict codesign passed. Restart `call_7fdc694dbb4f47c3bd24156a61bd38d3` completed `committed_active`; control revision `349056` reports running payload/app-server `74759`/`74764`, previous release `8775494b…04d6`, and null pending/failure.

- id: code-health-218-live-command-submit-surface-discovery
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_boundary_discovery
  depends_on: canonical main `90feb288b`; independent of installed code-health-216/217
  files: `LiveThreadCommandRuntime` traced/untraced submit methods, concrete adapters, all production callers and direct mocks/tests only
  base_commit: 90feb288b
  status: completed_read_only_no_go
  objective: Determine whether `submit_live_thread_op` is a redundant compatibility surface fully represented by `submit_live_thread_op_with_trace(..., None)`, or whether it has a distinct consumer/dispatch/error contract; remove at most one method or return NO-GO.
  problem_model: The trait exposes traced and untraced submit operations with the same command/result shape. A wrapper may be removable, but migrating many callers can increase churn without reducing underlying behavior, and trace-aware callers may intentionally express different instrumentation contracts.
  design_intent: Keep one authoritative command submission path and preserve trace propagation exactly. A GO must produce net API/implementation simplification, not merely replace a short wrapper with repeated `None` arguments or add a helper elsewhere.
  go_gate: GO requires an exact caller/impl/mock matrix, proof both methods share the same dispatch/return/error semantics when trace is absent, favorable before/after line/surface complexity, and fixed-reviewer approval before edits.
  invariants: Op ordering, generated submission id, W3C trace propagation/absence, cancellation, loaded-thread errors, external/native routing, refresh/append/turn behavior and all external APIs remain exact.
  forbidden_paths: No new extension trait/helper/facade, no tracing policy change, no implicit current-trace capture, no Op/schema change, no broad command routing rewrite, no altering caller-specific instrumentation. If deletion only spreads `None` boilerplate with no net simplification, return NO-GO.
  next_action: None. Preserve the two submit methods; remove this item from Active Work on the next progress refresh.
  validation: Owner mapped 14 production no-trace callers (11 app-server background/callback/MCP refresh and 3 agent-control) versus 9 request-scoped trace-aware callers. The no-trace State path uniquely records the test `ops_log` before `thread.submit`, while the traced path bypasses that capture and forwards the caller's `Option<W3cTraceContext>`; both eventually share session submission and current-span fallback when trace is absent. `FakeRefreshRuntime` is also intentionally non-equivalent: its no-trace method records successful refresh submissions, while its traced method returns `ThreadNotFound` even for `None`, and refresh tests depend on that behavior. Removing the no-trace method would scatter `None` across 14 callers and require a new source/branch distinction to retain caller-specific capture semantics, because `trace.is_none()` cannot distinguish a request-scoped missing trace from the existing background entrypoint. Fixed reviewer independently PASSed the NO-GO with no open findings. No code, tests, build, format or lint were run; `git diff --check` was clean and the tracked tree remained clean at `6a987597d`, with only the pre-existing untracked `apps/root-worker-prototype/artifacts/`.
  commit: none

- id: code-health-217-live-turn-runtime-surface-discovery
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer if and only if discovery reaches GO
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_boundary_discovery
  depends_on: canonical main `40329f472`; independent of code-health-216 pending Capsule delivery
  files: `LiveThreadTurnRuntime` three methods, their request-stage callers, native/external applicability, concrete adapters and direct tests only
  base_commit: 40329f472
  status: canonical_merged_installed_effective
  objective: Identify at most one turn-runtime capability or input payload field that has no distinct production consumer, is duplicated by an existing pre-submit stage, or can be narrowed without changing turn acceptance or resume semantics; delete or narrow it, or return NO-GO.
  problem_model: Run-config update, override validation and persisted-resume metadata reapplication share a trait but may deliberately occur at different request stages with distinct failure-before-enqueue and resume-only ordering. Superficial overlap must not collapse those transitions.
  design_intent: Keep validation before user-input enqueue, keep atomic config persistence/application and resume metadata authority at their current owners. Prefer deletion or payload narrowing only when exact caller/state-stage evidence proves redundancy.
  go_gate: GO requires an exact method/input-field-to-caller/impl/mock/stage matrix, native/external applicability proof, real net surface reduction, and fixed-reviewer approval before edits.
  invariants: Run-config atomicity, validation timing/errors, user-input enqueue ordering, persisted resume cwd/agent metadata, native/external behavior, reload semantics and all external APIs remain exact.
  forbidden_paths: No merging methods into a new enum/DTO, no moving validation after enqueue, no duplicated override application, no persistence/schema change, no external-provider capability claim, no broad turn processor rewrite, cache or compatibility shim. If all three stages are distinct, return NO-GO.
  discovery: All three methods have distinct native-only stages and remain. Run-config mutation validates, durably appends and commits under the settings lock; context override validation is non-mutating and strictly pre-enqueue; persisted resume metadata rebuilds loaded-native config/cwd/root agent metadata before accepting input or returning resume. External root turn/resume is already routed elsewhere. All run-config and resume inputs have real consumers.
  candidate: Delete only `CodexThreadTurnContextOverrides::windows_sandbox_level`. Exact search finds the DTO field, one destructure/forward into `SessionSettingsUpdate`, and one production constructor that always supplies `None`; `has_any_overrides` and `TurnStartParams` expose no ingress for it.
  design: Remove the dead override DTO field and its three local definition/forward/construction sites. Preserve the same-named real `SessionSettingsUpdate` and enqueue `Op` field and all Windows sandbox behavior outside this unreachable override path.
  review: Fixed reviewer implementation-before-edit and final exact-diff reviews PASS. Reviewer confirmed the unique constructor/consumer chain, retained queued `Op` and `SessionSettingsUpdate` Windows field, unchanged native/external routing, and no hidden Windows-specific ingress. PM exact-diff acceptance PASS: the canonical merge contains only three planned files and five deletions; all real Windows sandbox paths remain.
  implementation: Removed only the dead override DTO field, its destructure/forward into settings validation, and the sole constant-`None` construction. All three turn-runtime methods and real Windows sandbox paths remain unchanged.
  delivery: Batched with code-health-216 in schema-v2/293-entry Runtime Capsule `sha256:8775494b7fbc6486b9a18ea50021e1de2d416844696113168c5a580a1c2604d6`, built from canonical `338431f5edab1a5b30ea1fde1108024ec40881dd`. Restart `call_76987431ea2943ea9466dd8e13b71080` completed `committed_active`; manifest/release recomputation and deep strict codesign PASS; control revision `348593` shows running payload `69530`, app-server `69535`, previous release `d5972738…f9848`, and null pending/failure.
  next_action: None; installed effective.
  validation: Target rustfmt check PASS with only the known stable/nightly option warning; thread-service-api tests 6/6 PASS; focused app-server pre-enqueue invalid-permission test exits successfully; debug app-server build and diff check PASS. Cargo.lock churn restored exactly.
  commit: owner `e17bf0e90`; canonical merge `5e4e54daa`

- id: code-health-216-live-inspection-snapshot-surface-discovery
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer if and only if discovery reaches GO
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_boundary_discovery
  depends_on: canonical main `8f64fdd4c`; independent of installed code-health-213/214 and completed goal-runtime NO-GO
  files: `LiveThreadInspectionRuntime` copied snapshot methods (`live_thread_info`, `live_thread_snapshot`, config/config-refresh snapshot and feature read), their concrete adapters and production callers; direct tests only
  base_commit: 8f64fdd4c
  status: canonical_merged_installed_effective
  objective: Identify at most one inspection capability or payload field that has no distinct production consumer, is always overwritten before observation, or duplicates an existing narrower copied fact at the same authority/observation point; delete or narrow it without changing live inspection semantics, or return NO-GO.
  problem_model: The inspection runtime exposes several overlapping-looking copied snapshots, but callers may intentionally require different locks, freshness, partial-error surfaces or payload owners. The audit must distinguish superficial field overlap from a truly redundant capability.
  design_intent: Keep provider-neutral copied inspection facts narrow and owned by the live runtime. Prefer a local deletion or payload/signature narrowing with no replacement aggregate; do not reintroduce a broad registry or merge observation points.
  go_gate: GO requires an exact method/field-to-production-caller/impl/mock matrix, authority/lock/freshness proof, a real net surface reduction, and fixed-reviewer approval before edits.
  invariants: Loaded-set identity, live info/snapshot/config/config-refresh/feature values, error and unload races, observation timing, MCP refresh behavior, thread read/list behavior and all external APIs remain exact.
  forbidden_paths: No aggregate inspection DTO, cache/shared mutable snapshot, persisted/live merge, moved observation point, reduced freshness, altered partial errors, broad thread/read redesign, schema/protocol change or unsafe. Do not reopen performance-212 agent/runtime/watch overlay aggregation.
  discovery: All seven inspection methods have distinct production contracts and remain. `list_live_thread_ids` is a bulk native/external registry set; `is_live_thread_loaded` is a point-in-time freshness gate; `live_thread_info` avoids the config lock; full live/config snapshots serve different identity/config consumers; config-refresh returns cwd plus session layers for MCP; feature-enabled is a narrow per-feature read. Combining them would expand locks/payloads or change unload/partial-error semantics.
  candidate: Delete only `ThreadConfigSnapshot::profile_workspace_roots`. Exact search currently finds the field definition, native/external producers and fixtures but no production read. Same-named fields in `Config` and `CodexThreadTurnContextOverrides` have real consumers and are explicitly out of scope.
  design: Mechanically remove the unused copied DTO field and its producer/fixture initializers. Do not change the snapshot method, config owner, locks, observation timing, external-provider support or any source config/override field.
  review: Fixed reviewer implementation-before-edit design review PASS. Initial and incremental review confirmed the DTO-only scope and test-only accessor; reviewer caught Cargo.lock ordering churn, which was restored. Final exact-diff sanity review PASS with no findings or test gaps. PM exact-diff acceptance PASS: seven planned files only; seven inspection methods and all same-named real config/permission/override consumers remain.
  implementation: Removed the unused DTO field from `ThreadConfigSnapshot`, native/external producers and six fixtures. The now test-only `SessionConfiguration::profile_workspace_roots` accessor is gated with `#[cfg(test)]`; all real config, permission-profile and turn-override fields remain.
  delivery: Batched with code-health-217 in schema-v2/293-entry Runtime Capsule `sha256:8775494b7fbc6486b9a18ea50021e1de2d416844696113168c5a580a1c2604d6`, built from canonical `338431f5edab1a5b30ea1fde1108024ec40881dd`. Restart `call_76987431ea2943ea9466dd8e13b71080` completed `committed_active`; manifest/release recomputation and deep strict codesign PASS; control revision `348593` shows running payload `69530`, app-server `69535`, previous release `d5972738…f9848`, and null pending/failure.
  next_action: None; installed effective.
  validation: `thread-service-api` tests 6/6 PASS; focused external live-thread feature test 1/1 PASS; debug app-server build and diff check PASS. Broad package fmt check reports only existing repository-wide formatting drift/stable-toolchain warning and made no changes. Cargo.lock churn restored exactly.
  commit: owner `53c8be595`; canonical merge `60a0ebbc99`

- id: code-health-215-goal-runtime-surface-discovery
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer if and only if discovery reaches GO
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_boundary_discovery
  depends_on: canonical main `9e09f0f74`; independent of code-health-213/214 pending Capsule delivery
  files: `LiveThreadGoalRuntime`, its five side-effect methods, concrete adapters, production callers and direct mocks/tests only
  base_commit: 9e09f0f74
  status: completed_no_go
  objective: Identify at most one goal-runtime capability that has no distinct production consumer, duplicates another retained transition, or can be replaced by an existing narrower runtime fact/effect without changing goal semantics; delete or narrow it, or return NO-GO.
  problem_model: The trait currently groups external mutation preparation, set/clear effects, resume effects and idle continuation. These may be five distinct state transitions, but any obsolete forwarding surface should be removed rather than retained by inertia.
  design_intent: Preserve app-server ownership of persisted goal mutation and ordered notification; keep live runtime responsible only for exact prepare/apply/continue side effects. Prefer a local deletion or signature narrowing at the existing owner/observation point.
  go_gate: GO requires a complete method-to-caller/impl/mock and transition matrix, proof of a real net surface reduction with no substituted abstraction, and fixed-reviewer approval before edits.
  invariants: Persisted mutation ordering, prepare barrier, set/clear effects, resume/reload restoration, idle-only continuation, active-goal liveness, cancellation/error behavior and all external APIs remain exact.
  forbidden_paths: No merging set/clear into a new enum/DTO, no persisted schema/state change, no altered ordering or error surface, no skipping prepare barriers, no special-case tool/UI/provider logic, no broad goal state-machine rewrite. If each method represents a distinct transition, return NO-GO.
  discovery: NO-GO. Preparation is the pre-persist accounting barrier; set and clear apply distinct post-persist effects; resume restores runtime accounting without starting work; idle continuation is deliberately delayed until response/snapshot/replay ordering is complete. Each method has a distinct production caller, concrete effect and regression coverage.
  rejected: Removing preparation loses old-goal usage accounting. Combining set/clear requires the forbidden replacement enum and still retains distinct branches. Folding resume restoration into continuation starts work too early or loses paused/budget/complete cleanup. Reusing normal set continuation cannot preserve running/cold resume ordering.
  review: Fixed reviewer read-only boundary/design audit PASS, confirming the five transitions are distinct and NO-GO is the correct result.
  next_action: Complete NO-GO. Preserve the current five-method transition boundary unless the underlying goal state machine itself changes under a separately designed tranche.
  validation: Read-only caller/implementation/test/transition matrix and reviewer audit only; no tracked edits, tests, build, format, lint or benchmark. Dev tracked clean; existing untracked artifacts untouched.
  commit: none

- id: code-health-214-feedback-runtime-surface-discovery
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer if and only if discovery reaches GO
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_boundary_discovery
  depends_on: canonical main `6a4808c84`; independent of code-health-213 pending Capsule delivery
  files: `LiveThreadFeedbackRuntime` / `AppServerLiveThreadFeedbackRuntime`, their copied metadata methods, concrete adapters and production callers; minimum direct tests only
  base_commit: 6a4808c84
  status: canonical_merged_installed_effective
  objective: Identify at most one feedback-only runtime capability or payload field that has no distinct production consumer, duplicates an existing retained copied fact, or can be narrowed at the existing observation point; delete or narrow it without changing feedback upload behavior, or return NO-GO.
  constraints: Build an exact trait-method-to-production-caller/implementation/mock matrix and distinguish test-only helpers. Exclude feedback policy/content, upload transport, persistence/schema, rollout mutation, general thread inspection, lifecycle state machines and public protocol changes.
  go_gate: GO requires a real surface or payload reduction, complete caller/impl/mock evidence, a local deletion or signature narrowing with no replacement abstraction, and focused compile/behavior coverage. Fixed reviewer approval required before edits.
  invariants: Feedback subtree selection, guardian rollout lookup, session source, live rollout path fallback/error semantics, upload ordering, redaction/content and all external APIs remain exact.
  forbidden_paths: No new facade, aggregate DTO, cache, compatibility shim, schema/state change, behavior rewrite or migration of unrelated inspection capabilities. If every method/field has a distinct production consumer, return NO-GO.
  discovery: Candidate GO. Subtree ids, live rollout path and guardian trunk rollout path each have distinct per-thread production consumers and are retained. `session_source` has one consumer in feedback upload, but is process-scoped immutable composition data rather than a live-thread fact; the same `MessageProcessorArgs.session_source` already seeds `ThreadService` at the shared composition root.
  design: Remove only `session_source` from `LiveThreadFeedbackRuntime` and its State/Service forwarding implementations. Inject the existing immutable `SessionSource` directly into the private `FeedbackRequestProcessor` at its sole construction point and clone that field into upload options. No new trait, DTO, facade, cache, compatibility shim or schema/state.
  before_after: Feedback runtime surface 4 methods -> 3 true feedback live-metadata methods. Delete two forwarding implementations and one indirect read; preserve the same copied value, owner lifetime and sole consumer.
  review: Fixed reviewer implementation-before-edit design review PASS. Initial exact-diff review PASS; after the missing import repair and exact restoration of build/format churn, incremental review and final sanity review PASS with no blocking findings. PM exact-diff acceptance PASS: the canonical merge contains only the approved four files and preserves the retained inherent `ThreadService::session_source` API and sole feedback constructor path.
  implementation: Removed the process-scoped immutable `session_source` capability from the feedback live runtime and both forwarding implementations. `FeedbackRequestProcessor` now receives the same existing composition-root value directly; the other three per-thread metadata methods are unchanged.
  delivery: Batched with code-health-213 in schema-v2/293-entry Runtime Capsule `sha256:d59727380b656cf0772caeb07f6078c927d6d51b6151610dcc086e84ff0f9848`, built from canonical `a5df980c56f464028fe4b7c966131ab5f05b68a2`. Restart `call_4292acd47af84cb2a9b643bde3f34b0d` completed `committed_active`; manifest/release recomputation and deep strict codesign PASS; control revision `348203` shows running payload `64871`, app-server `64880`, previous release `e4cc6493…86b6e`, and null pending/failure.
  next_action: None; installed effective.
  validation: Target rustfmt completed with only the known nightly-config warning; app-server feedback processor tests 9/9 PASS; focused thread-service native/external feedback rollout path test PASS; `cargo check -p app-server`, debug app-server build and diff check PASS. Cargo.lock and recursive-rustfmt noise restored exactly.
  commit: owner `6930fde1f`; canonical merge `022d77e65a`

- id: code-health-213-memory-consolidation-handle-surface-discovery
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer if and only if discovery reaches GO
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_boundary_discovery
  depends_on: canonical main after performance-212 NO-GO record; independent of installed thread read/history tranches
  files: `AppServerMemoryConsolidationThreadHandle` and its concrete adapter/callers for submit input, status, wait, token usage and shutdown; minimum direct tests only
  base_commit: c5ed4cba1
  status: canonical_merged_installed_effective
  objective: Identify at most one capability exposed by the memory-consolidation-specific live handle that has no production consumer, is duplicated by another retained capability, or can be replaced by an existing narrower copied fact; delete or narrow it without changing memory startup/shutdown behavior, or return NO-GO.
  constraints: Build an exact trait-method-to-production-caller matrix and distinguish test-only helpers. Exclude memory policy, prompts, persistence/schema, general ThreadProvider/runtime APIs, lifecycle state machines and feature behavior.
  go_gate: GO requires a real surface reduction, complete caller/impl/mock evidence, a local deletion or signature narrowing with no replacement abstraction, and focused compile/behavior coverage. Reviewer approval required before edits.
  invariants: Memory consolidation start/submit/status/wait/token accounting/shutdown ordering, cancellation, errors, loaded-thread ownership and all external APIs remain exact.
  forbidden_paths: No new facade, aggregate handle, compatibility shim, state/cache/schema change, behavior rewrite or method renaming without net surface deletion. If every method has a distinct production consumer, return NO-GO.
  discovery: GO. Submit, agent status, passive termination wait and shutdown-and-wait each have distinct production consumers and semantics. The sole `token_usage_info() -> Option<TokenUsageInfo>` consumer immediately extracts only `total_token_usage`; no memory-handle mock or alternate implementation consumes the wider payload.
  design: Rename/narrow only that memory-specific capability to `total_token_usage() -> Option<TokenUsage>`. The existing blanket adapter keeps the same `usage_snapshot(Exclude)` observation and moves out `total_token_usage`; `MemoryConsolidationAgent` directly forwards the narrow fact. No new trait, DTO, facade, compatibility shim or general runtime method.
  before_after: The object-safe memory handle no longer exposes unused last-token/model-context fields. Remove the wide `TokenUsageInfo` dependency and the caller's five-line map/extraction; retain identical None/Some and observation semantics. Mock surface remains zero.
  review: Fixed reviewer implementation-before-edit design review PASS and final exact-diff code review PASS with no findings. PM exact-diff acceptance PASS: the canonical merge contains only the two expected app-server files and preserves object safety, owned field move, observation point and all retained capabilities.
  delivery: Batched with code-health-214 in schema-v2/293-entry Runtime Capsule `sha256:d59727380b656cf0772caeb07f6078c927d6d51b6151610dcc086e84ff0f9848`, built from canonical `a5df980c56f464028fe4b7c966131ab5f05b68a2`. Restart `call_4292acd47af84cb2a9b643bde3f34b0d` completed `committed_active`; manifest/release recomputation and deep strict codesign PASS; control revision `348203` shows running payload `64871`, app-server `64880`, previous release `e4cc6493…86b6e`, and null pending/failure.
  next_action: None; installed effective.
  validation: Target rustfmt completed with only the known stable/nightly config warning and no diff change; focused adapter test 1/1 PASS; `cargo check -p app-server`, debug app-server build and diff check PASS. Build-induced Cargo.lock ordering churn restored.
  commit: owner `f5afcaf9d`; canonical merge `8891556d20`

- id: performance-212-thread-read-live-overlay-roundtrip-discovery
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer if and only if discovery reaches GO
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_performance_discovery
  depends_on: canonical main after performance-211 NO-GO record; follows installed performance-205 and excludes its dead metadata-only active-turn snapshot
  files: loaded/running `thread/read` after authoritative `ThreadReadView` acquisition through final live lifecycle/status/usage/active-turn overlay; immediate narrow runtime read methods and tests only
  base_commit: 884437cc5
  status: completed_no_go
  objective: Identify at most one pair of live facts fetched from the same underlying runtime state through redundant lock/snapshot/await round trips during one thread/read final overlay, and determine whether an existing narrow copied snapshot can serve both; otherwise return NO-GO.
  constraints: Count exact runtime calls, locks and copied payloads for loaded includeTurns true/false and active/inactive turns. Exclude authoritative history acquisition, persisted/cold projection, thread/list/turns-list, protocol/schema and broad runtime API redesign.
  go_gate: GO requires reachable duplicate synchronization/snapshot work, proof the facts share one authority and observation point, an existing or strictly narrower local copied read, quantified before/after calls/locks and deterministic parity coverage. Reviewer approval required before edits.
  invariants: Lifecycle/status/idle flags, token/context usage, active turn/item visibility, observation ordering, loaded single-snapshot authority, cold fallback, errors and wire schema remain exact.
  forbidden_paths: No broad aggregate runtime DTO, no cache/shared mutable response, no reduced freshness or moved observation point, no restored persisted/live merge, no schema change, unsafe or wall-clock-only evidence. If facts intentionally observe different moments or owners, return NO-GO.
  discovery: NO-GO tendency. Loaded identity/config, authoritative display+usage, post-projection loaded freshness, agent status, runtime/post-turn status, app-server watch status and active-turn snapshot are separate calls, but most use distinct owners, locks and observation points. Token/context usage is already co-snapshotted with authoritative display history.
  closest_candidate: Agent status and runtime status use the same narrow lifecycle trait but read distinct agent-watch and session post-turn state. Their independent awaits permit `agent=Some/runtime=None` across unload or second-read failure; keeping one Arc or adding a pair snapshot would change freshness/partial-error combinations and create a new aggregate contract.
  rejected: Reusing the initial loaded snapshot moves the unload observation earlier. Active turn belongs to app-server ThreadState and is intentionally read after lifecycle/watch status. Watch status belongs to the ordered listener manager. None can be merged without crossing owner or observation boundaries.
  before_after: No safe local after state. The only possible saved registry lookup requires a new aggregate DTO and changed race semantics, failing the GO gate.
  review: Fixed reviewer read-only design review PASS, confirming the NO-GO and that pair aggregation would alter partial errors, unload races and freshness.
  next_action: Complete NO-GO. Preserve the current observation ordering and independent error surfaces.
  validation: Read-only call/lock/authority trace and reviewer audit only; no tracked edits, tests, format, check or build. Existing untracked artifacts untouched.
  commit: none

- id: performance-211-persisted-lifecycle-last-turn-reconstruction-discovery
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer if and only if discovery reaches GO
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_performance_discovery
  depends_on: canonical main after performance-210 NO-GO record; evidence from performance-209 pass map; installed performance-207/209
  files: `apply_persisted_thread_lifecycle_status` missing-status fallback and the direct rollout-to-turn/latest-turn helpers it invokes; minimum direct tests only
  base_commit: 6781b5db3
  status: completed_no_go
  objective: Determine whether missing stored lifecycle status reconstructs and allocates every persisted turn only to inspect the latest turn, and whether an existing or local latest-turn projection can remove O(T/I payload) reconstruction while preserving exact terminal fallback semantics; otherwise return NO-GO.
  constraints: Trace Shutdown, explicit stored status, completed/failed/interrupted/in-progress last-turn states, compacted histories and completion-message lookup. Exclude usage/stats, final includeTurns population, store/schema/query, protocol and broad display/history projector redesign.
  go_gate: GO requires a reachable fallback that builds full turns with only the last consumed, exact grouping/order equivalence for the latest turn, quantified allocation/traversal savings, a local design and deterministic parity matrix. Reviewer must approve before edits.
  invariants: Persisted lifecycle/status, completion/error message, current-status authority, Shutdown behavior, compact boundaries, loaded/cold authority, history errors, returned turns and wire schema remain exact.
  forbidden_paths: No heuristic reverse raw-item scan, raw markers/tool-name special cases, new cache/schema/index/state, duplicated turn reconstruction rules, broad projector API or altered stored-status precedence. If exact latest-turn grouping requires reimplementing the state machine, return NO-GO.
  discovery: NO-GO tendency. The lifecycle fallback ultimately consumes only the last reconstructed Turn's id/status/error, plus a separate completion-message lookup, but the authoritative builder must still retain and mutate prior turns for late completion/abort, retraction/upsert, rollback truncation and item-index recomputation, compaction/replacement reconciliation and synthetic runtime-activity turns.
  existing_paths: `active_turn_snapshot` still clones from a builder that owns the complete turn/item vector. A `finish().pop()` convenience would preserve the same O(T+I payload) allocation and provide no performance improvement. There is no existing exact streaming/finalize-last projection.
  rejected: A raw reverse scan is not equivalent. An exact low-retention projection requires a new general `ThreadHistoryBuilder` retention/projection mode and changes across its mutation/rollback state machine, crossing the explicit broad-builder/API NO-GO boundary and risking duplicated grouping rules.
  before_after: Current fallback is one O(H) forward reconstruction plus O(T+I payload) allocation and O(1) final-turn consumption, with a separate O(H) completion lookup. The desired O(latest-turn payload) retention cannot be reached locally with current authoritative APIs.
  review: Fixed reviewer read-only design review PASS, confirming the NO-GO reasoning and the absence of an existing exact low-allocation path.
  next_action: Complete NO-GO. Revisit only if the authoritative history builder later gains an independently justified projection/retention mode.
  validation: Read-only consumer/reconstruction trace and reviewer audit only; no tracked edits, tests, format, check or build. Existing untracked artifacts untouched.
  commit: none

- id: performance-210-cold-read-resume-history-handoff-discovery
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer if and only if discovery reaches GO
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_performance_design_discovery
  depends_on: canonical main `ef26f187a`; follows performance-208 consumer-map NO-GO and installed performance-207/209
  files: `ensure_persisted_native_thread_loaded`, its exact caller in thread/read, external-root and unknown-agent-role cold fallback into `read_thread_view`; minimum local result/error types and tests only
  base_commit: ef26f187a
  status: completed_no_go
  objective: Determine whether external-root or unknown-agent-role thread/read paths read and parse the same persisted rollout twice, and whether the first already-owned `StoredThread` can be handed to the cold read locally to remove exactly one O(H+B) load/parse without changing native resume or error semantics; otherwise return NO-GO.
  constraints: Produce an exact branch/state table for native resume success/failure, external root, unknown role, already-loaded and corrupt/missing history. Exclude schema/cache/index changes, store query redesign, general resume API redesign, thread/list/turns-list and provider architecture.
  go_gate: GO requires proof of duplicate same-request history work on reachable branches, an existing-owned value with no competing consumer, a narrow typed handoff that is simpler than current reread, quantified before/after I/O/parse work and deterministic branch-parity coverage. Reviewer must approve design before edits.
  invariants: Native resume side effects and loaded authority; external roots remain cold/readable; unknown-role read-only fallback and restart diagnostics; run config/InitialHistory; typed missing/corrupt/unsupported errors; subscriptions, lifecycle overlays, metadata/turns and wire schema remain exact.
  forbidden_paths: No persisted state/schema/cache, no broad `ThreadService` or provider API, no cloning full history to preserve both paths, no swallowing/retyping errors, no changing resume timing or source authority, no unsafe/raw marker inference/wall-clock-only evidence.
  discovery: Conditional GO. Already-loaded and native resume-success paths read once and then use live authority; ordinary typed failures read once and return. External roots discard a still-owned full `StoredThread` after extracting run config/root facts, then cold read it again. Unknown-role read-only fallback discards the same first read with the original resume error, then rereads persisted history.
  branch_design: Add only an app-server-private ensure outcome for the thread/read caller: external-cold carries the owned `StoredThread`; unknown-role carries `{stored_thread, original_error}` beside each other. Keep the existing wrapper/result for startup and all other callers, mapping external to the same Ok and unknown-role to the exact original Err. Thread/read may consume the handoff only in its existing external/unknown read-only branches.
  before_after: Reachable external/unknown thread/read branches change from two full O(H+B) store loads/parses to one, with no full-history clone. Already-loaded, native success, ordinary failures and missing/corrupt history remain one read and unchanged.
  rejected: Never attach `StoredThread` to `JSONRPCErrorError`, change error classification, turn arbitrary resume errors into read-only success, propagate a new type across crates/traits, duplicate ensure logic, or clone history to preserve two consumers. Any such requirement converts the candidate to NO-GO.
  design_review: FAIL. Before unknown-agent-role resolution, `stored_thread_to_initial_history(&stored_thread)` already clones the full `history.items`. A private handoff could remove the second store read/parse but would still leave a full transient history clone that is immediately discarded on the unknown-role error, violating the tranche's explicit no-full-history-clone condition.
  rejected_after_review: External-root alone can hand off the owned `StoredThread` before any history clone, but does not satisfy this tranche's required external+unknown coverage. Removing the unknown clone requires earlier role/config preflight with changed error ordering, moving history then rebuilding native-success display/lifecycle consumers, or broad borrowed `InitialHistory`/config signature propagation; each crosses the declared NO-GO boundary.
  review: Fixed reviewer returned FAIL with the blocking ordering/clone evidence; private outcome and startup wrapper compatibility were otherwise acceptable.
  next_action: Complete NO-GO. Do not implement an external-only subset or relax the zero-clone/branch-coverage contract.
  validation: Read-only design and reviewer audit only; no tracked edits, tests, format, check or build. Existing untracked artifacts untouched.
  commit: none

- id: performance-209-cold-thread-history-projection-pass-discovery
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer if and only if discovery reaches GO
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_performance_discovery
  depends_on: canonical main after performance-208 NO-GO record; evidence from its cold-history consumer map; independent of pending performance-207 delivery
  files: `thread_from_stored_thread` and the immediate rollout-item projection helpers for usage/context usage, stats and persisted lifecycle fallback; minimum direct tests only
  base_commit: 065cfc5b9
  status: canonical_merged_installed_effective
  objective: Determine whether the same cold rollout history is traversed or reconstructed more than once for usage/context usage, stats and lifecycle fallback, and whether at most one pass can be safely removed or fused using existing facts; otherwise return NO-GO.
  constraints: Trace exact iteration counts and shared derived facts for normal, missing-status fallback and includeTurns true/false paths. Exclude history load/parse, resume/restart diagnostics, final turns population, store/schema/query, protocol and broad projector/runtime redesign.
  go_gate: GO requires a reachable O(H) redundant pass or reconstruction, proof that existing outputs can be produced without changing authority/order, a local design with quantified before/after traversals and deterministic parity coverage. Reviewer must approve before edits.
  invariants: Token/context usage, stats, persisted lifecycle/status/last-turn fallback, turn output, loaded/cold authority, corrupt-history errors, response fields and wire schema remain exact.
  forbidden_paths: No new cache/schema/index/state, no history-free metadata shortcut, no duplicated projection logic, no broad aggregate DTO/API unless current local consumers prove it strictly simpler, no unsafe, raw-marker inference or wall-clock-only evidence.
  discovery: GO. Persisted token and context usage each independently reverse-scan the same H rollout items with distinct early-stop semantics. Stats requires a forward full scan, while persisted lifecycle separately needs terminal-status lookup and sometimes full turn reconstruction; those consumers share no safe local derived fact and remain untouched.
  design: Extract narrow per-item token and tri-state context projectors, keep the public independent latest-value helpers delegating to them, and make only `apply_thread_usage_from_rollout_items` run one reverse loop with separate resolved flags. TokenCount(None) remains unresolved; zero ContextUsage and Compacted resolve context to none while token scanning may continue.
  before_after: Usage projection visits `Kt + Kc` items before, worst-case `2H`; after it visits `max(Kt,Kc)`, worst-case `H`, saving `min(Kt,Kc)` visits with no new collection, vector or turn reconstruction. Stats, lifecycle and final turn population are unchanged.
  review: Fixed reviewer approved the design before edits, gave final exact-diff PASS and confirmed the rustfmt-finalized diff; no findings or abstraction expansion.
  merge: canonical main merge commit `8ee800ca2`; PM exact-diff acceptance PASS.
  capsule_delivery: Installed effective via restart call `call_f58694c91b874af3862b38b0dd70e5c9`. Complete Runtime Capsule `sha256:e4cc649338f9a664d390492b78717b52553e0de58efd3a6dcc96f25e43786b6e` was built from canonical source `bdfa19445de2c5db8ed5abfc67b4b95a5fa1c42f`; schema-v2 manifest, darwin/arm64 target, 293 entries, declared entrypoint/app-server, cooperative supervision contract and deep strict codesign passed. Control revision `347743` records current `e4cc6493...86b6e`, previous `0a0efd2f...854f4`, phase `running`, payload PID/PGID `57980`, no pending selection and no last failure; app-server PID `57991` runs from the same artifact root.
  next_action: Complete. Installed-effective evidence recorded.
  validation: Combined deterministic parity regression 1/1; token replay 3/3; context replay 10/10; persisted lifecycle 11/11; stored-thread projection 5/5; two exact cold includeTurns/summary integrations PASS; target rustfmt, `cargo check -p app-server`, debug app-server build and diff check PASS. Cargo.lock ordering churn restored.
  commit: `582c62fd2`

- id: performance-208-cold-thread-read-metadata-authority-discovery
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer if and only if discovery reaches GO
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_performance_discovery
  depends_on: canonical main `4c11d7920`; independent of pending performance-207 delivery
  files: cold/unloaded `thread/read(includeTurns=false)` authority acquisition through metadata-only `ThreadReadResponse`; minimum direct store/runtime helper and tests only
  base_commit: 4c11d7920
  status: completed_no_go
  objective: Determine whether cold metadata-only thread/read performs an avoidable O(history payload) rollout load, parse, clone or turn reconstruction with no response/config/restart consumer; identify at most one local removal or return NO-GO.
  constraints: Trace the exact cold/unloaded includeTurns=false path and every consumer of persisted items, run config, restart metadata, diagnostics and lifecycle overlay. Compare loaded metadata-only and cold includeTurns=true only to preserve authority semantics. Exclude loaded snapshot internals, thread/list, thread/turns/list, store schema/query redesign, protocol/schema and runtime architecture redesign.
  go_gate: GO requires a reachable production request, proof that the skipped payload has no consumer or can be replaced by an existing metadata fact, quantified O(history) before/after work, exact fallback/error semantics and deterministic structural/integration coverage. Reviewer must approve design before edits.
  invariants: Cold metadata fields, run config/restart history, lifecycle/status/usage overlay, source/provider/model/cwd/title/timestamps, agent metadata, errors/diagnostics and wire schema remain exact; includeTurns=true and loaded authority are unchanged.
  forbidden_paths: No new cache/schema/index/persisted state, no loaded-to-persisted merge, no dropping run config or restart facts, no extra query per thread, no broad store/runtime API, no raw-marker inference, no unsafe or wall-clock-only evidence.
  discovery: NO-GO. `ensure_persisted_native_thread_loaded` first reads full history for native resume/config and external-root facts. The remaining cold read calls `thread_store.read_thread(include_history=true)` and its metadata-only projection still consumes rollout history for token/context usage replay, stats and terminal lifecycle fallback; unknown-role fallback also needs history run config and runtime restart diagnostics. `includeTurns=false` skips only final turn population.
  consumer_map: Store metadata supplies identity, source/provider/model/cwd/title/timestamps, persisted status and agent/git/skill metadata. Rollout history remains authoritative for context usage, token usage replay, stats, missing-status terminal lifecycle/last turn, resume InitialHistory/config and unknown-role restart diagnostics. The final live overlay does not replace those facts.
  rejected: `include_history=false` loses required facts and changes corrupt-history typed errors. Stored `token_usage` alone does not cover context usage/stats/lifecycle/restart facts. Reusing ensure's parsed history would require a new cross-control-flow resume/read handoff and error contract across native, external and unknown-role branches, exceeding the local tranche and its API/schema constraints.
  before_after: No safe local after state. Retain the current O(H+B) cold history load/parse; external or unknown-role paths may still read twice. Any future removal requires an authoritative persisted summary/schema or a separately designed resume-read history handoff.
  review: Not required because discovery returned NO-GO before design or edits.
  next_action: Complete NO-GO. Use the observed repeated history consumers only as evidence for a separately bounded traversal audit; do not reopen history-free metadata reads without a new authority design.
  validation: Read-only call/consumer trace; no tracked edits, tests, format, check or build. Existing untracked artifacts untouched.
  commit: none

- id: performance-207-thread-turns-list-response-ownership-discovery
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer if and only if discovery reaches GO
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_performance_discovery
  depends_on: canonical main `47d2b0cb7`; follows installed performance-205 and test-only code-health-206
  files: `thread/turns/list` after authoritative loaded/cold turn acquisition through view filtering, pagination and final response assembly; minimum direct helpers/tests only
  base_commit: 47d2b0cb7
  status: canonical_merged_installed_effective
  objective: Identify at most one reachable O(returned-turn/item payload) clone, reconstruction or redundant traversal in `thread/turns/list` response assembly that has no distinct consumer; otherwise return NO-GO.
  constraints: Trace loaded/running and cold/unloaded authority, `TurnItemsView::Full` and summary/default projection, cursor/limit boundaries and initialization-tools display items. Exclude authority acquisition/history parsing already optimized, `thread/read`, `thread/list`, store queries/schema, protocol/schema and runtime architecture redesign.
  go_gate: GO requires exact ownership/call-site evidence, a local consume/borrow/single-pass repair, quantified before/after work, unchanged pagination/view semantics and deterministic structural regression coverage. Reviewer must approve the design before production edits.
  invariants: Turn order, cursor and nextCursor behavior, limit handling, full/summary item projection, typed InitializationTools visibility, loaded/cold parity, errors and wire schema remain exact.
  forbidden_paths: No cache, unsafe/shared mutable DTO, store/query/schema change, loaded-to-persisted fallback, broad projector/runtime API redesign, concurrency reduction, raw marker/tool-name filtering or wall-clock-only evidence.
  discovery: GO. Both live and cold authority return an owned `Vec<RolloutItem>`. In the loaded branch `items` has no later consumer, but the borrowed projector scans H items, deep-clones the P display-eligible payloads into a second vector, and only then reconstructs turns. The cold branch already uses the owned projector. All later prune, view, pagination and response stages move their payloads.
  design: Consume the loaded branch's already-owned items with the existing `build_display_turns_from_owned_rollout_items(items)` helper. Do not change authority acquisition, filtering, prune/view/pagination order, projector APIs or the cold branch.
  before_after: Loaded path removes P deep `RolloutItem` clones and the second payload vector after the authoritative H-item vector has already been acquired; reconstructed T/I and returned R/Ir payloads remain identical. Cold path is unchanged.
  review: Fixed reviewer approved the design before editing and gave exact-diff final PASS on the one-line implementation; no findings. Ownership, predicate/order, source timing, helper visibility and all invariants remain exact.
  merge: canonical main merge commit `10cd751c1`; PM exact-diff acceptance PASS.
  capsule_delivery: Installed effective via restart call `call_f58694c91b874af3862b38b0dd70e5c9`. Complete Runtime Capsule `sha256:e4cc649338f9a664d390492b78717b52553e0de58efd3a6dcc96f25e43786b6e` was built from canonical source `bdfa19445de2c5db8ed5abfc67b4b95a5fa1c42f`; schema-v2 manifest, darwin/arm64 target, 293 entries, declared entrypoint/app-server, cooperative supervision contract and deep strict codesign passed. Control revision `347743` records current `e4cc6493...86b6e`, previous `0a0efd2f...854f4`, phase `running`, payload PID/PGID `57980`, no pending selection and no last failure; app-server PID `57991` runs from the same artifact root.
  next_action: Complete. Installed-effective evidence recorded.
  validation: Target rustfmt check PASS; pagination units 6/6, items-view projection 7/7, display projection/owned parity 35/35, and five exact loaded/cold/pagination/view/typed-InitializationTools integrations PASS; `cargo check -p app-server`, debug app-server build and diff check PASS. Build-induced Cargo.lock ordering churn was restored.
  commit: `982c4db02`

- id: code-health-206-fresh-loaded-init-tools-display-contract-diagnosis
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer only if implementation is approved
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_test_contract_diagnosis
  depends_on: canonical main after performance-205 merge; stable pre-existing failure observed during performance-205 validation
  files: `thread_read_include_turns_omits_initial_context_for_fresh_loaded_thread`, loaded display snapshot/history projection and initial-context display filtering only
  base_commit: 0c345688a
  status: canonical_complete_test_only
  objective: Determine whether a fresh loaded `thread/read(includeTurns=true)` exposing initialization-tools display turns is a production contract regression or a stale test expectation, identify the authoritative display/history rule, and propose the smallest correct repair or return NO-GO.
  constraints: Read-only diagnosis first. Reproduce the exact test path and distinguish persisted history, live display snapshot and model-visible context. Do not conflate init-only model context with typed display turns.
  go_gate: GO requires evidence of the intended current contract, a deterministic local production or test-only repair, and coverage that preserves loaded authoritative history, reload visibility and transparency invariants.
  invariants: Loaded `thread/read` remains provider-neutral, complete and single-snapshot consistent; actual provider-visible inputs and typed display items remain auditable; no raw-marker filtering or persisted-history rewrite.
  forbidden_paths: No hiding real provider-visible content, raw string/tool-name special cases, loaded-to-persisted fallback, broad history projector rewrite, schema change, timing sleeps or weakening assertions without a replacement contract.
  diagnosis: GO, test expectation stale. Fresh runtime emits and persists a typed `InjectedContextKind::InitializationTools` item whose JSON sections exactly audit the real provider-visible tool configuration. Loaded snapshots and cold restore intentionally preserve that typed fact once, while model message history intentionally does not duplicate the Tools JSON.
  contract_evidence: Runtime tests require exact tool-spec payload parity, durable typed rollout visibility and no duplicate model-history message; app-server compaction/restart tests require loaded-to-cold id/payload equality. The July empty-turn expectation predates the October typed transparency/durability contract.
  design: Test only. Update both same-source stale expectations in `thread/read` and `thread/turns/list` fresh-loaded tests to require exactly one typed InitializationTools item, canonical title, nonempty preview and one Tools section containing a nonempty valid JSON array. Do not bind tool count or names. Keep includeTurns=false empty-turn coverage and reuse existing restart/compaction equality tests.
  rejected: Production filtering would hide real provider-visible input and break loaded/cold parity; raw title/tool-name markers and persisted-history rewriting violate typed display architecture.
  pre_design_review: PASS. Fixed reviewer confirmed both loaded APIs share the live display snapshot authority and the October typed transparency/durability contract supersedes both July empty expectations. A local test-only helper should assert exactly one typed InitializationTools item, canonical title, stable preview phrase and one nonempty JSON-array Tools section without binding count/names.
  implementation: Both fresh-loaded tests now wait for the typed item completion, request full items where summary projection would be lossy, and share a test-only assertion for exactly one typed InitializationTools item with canonical title/preview and a single nonempty JSON-array Tools section. Production remains unchanged.
  review: Fixed reviewer final exact-diff re-review PASS after correcting the typed wait placement; no blocking findings or production changes.
  merge: canonical main merge commit `a15436c8d`; PM exact-diff acceptance PASS.
  next_action: Complete. Pure test-contract repair requires no Runtime Capsule delivery.
  validation: Final thread/read exact test PASS twice consecutively; final thread/turns/list exact test PASS twice consecutively; target rustfmt check and diff check PASS. Workspace-wide fmt still reports unrelated pre-existing formatting drift outside the target file.
  commit: `78b060426`

- id: performance-205-thread-read-final-overlay-ownership-discovery
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer only if implementation is approved
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_performance_discovery
  depends_on: canonical main `68f27514e`; independent of pending performance-204 delivery
  files: `thread/read` after authoritative loaded/cold snapshot acquisition through final metadata/lifecycle overlay and `ThreadReadResponse` assembly
  base_commit: 68f27514e
  status: canonical_merged_installed_effective
  objective: Identify at most one repeated O(thread-payload) clone, metadata reconstruction or complete projection after `thread/read` has acquired its authoritative loaded or cold snapshot and before returning the final wire response; otherwise return NO-GO.
  constraints: Read-only trace of loaded/running and cold/unloaded read, including `includeTurns`/history modes and final live metadata overlays. Exclude snapshot acquisition/history parsing already optimized, thread/list, store schema/query, protocol/schema, Git repository reads and runtime architecture redesign.
  go_gate: GO requires a reachable production request, the same owned payload copied or rebuilt more than once without distinct consumers, a local consuming/borrowing fix, exact loaded/cold authority preservation and deterministic structural coverage.
  invariants: Turns/items ordering and completeness, includeTurns behavior, lifecycle/status/usage, cwd/source/provider/model/title/timestamps, agent metadata/tree, errors/diagnostics and wire schema remain exact.
  forbidden_paths: No cache, store/schema/query change, loaded/persisted merge restoration, unsafe/shared mutable DTO, broad runtime/projector API redesign or wall-clock-only evidence.
  discovery: GO. `read_thread_view` returns `(ThreadReadView, bool)` from every authority branch but immediately discards the bool. Loaded `includeTurns=false` nevertheless calls `active_in_progress_turn_snapshot().await.is_some()` to produce that dead value; the helper constructs or clones an owned active `Turn`. The unified final lifecycle overlay later reads the authoritative lifecycle facts it actually consumes.
  design: Replace the discarded tuple carrier with a direct `ThreadReadView` expression across all branches and delete the loaded metadata-only active-turn snapshot call. Keep the final lifecycle overlay as the sole lifecycle consumer; do not add a bool API or alter shared runtime/state traits.
  before_after: Loaded + `includeTurns=false` + active turn removes one O(active-turn payload) owned snapshot/clone plus one mutex/await read. Loaded with turns and all cold paths remain unchanged; final overlay retains its required 0/1 active snapshot.
  evidence: The discarded tuple value has no observer, error surface or downstream reuse. Final Thread is moved into `ThreadReadResponse`; run config and restart history still derive from separately retained persisted items where required.
  risk: Removing a semantically empty await narrows only the scheduling window; final overlay still executes after Thread projection and reads the latest runtime facts. Do not expand into final overlay optimization.
  pre_design_review: PASS. Fixed reviewer confirmed the bool is discarded in every branch, the snapshot read has no error or legitimate side-effect contract, all loaded/cold fallback and typed-error paths can remain mechanically identical, and the unified final overlay retains its sole authority. Direct `ThreadReadView` branch results are simpler than preserving a false tuple carrier.
  implementation: `read_thread_view` now returns direct `ThreadReadView` values from every loaded/cold and includeTurns branch. The discarded tuple scaffold and loaded metadata-only active-Turn snapshot await are removed; the unified final lifecycle overlay is unchanged.
  review: Fixed reviewer exact-diff final PASS with no blocking findings; all typed errors, before-first-user fallback, cold store/subscription/reconcile paths and final lifecycle authority remain exact.
  merge: canonical main merge commit `cc6e4e682`; PM exact-diff acceptance PASS.
  capsule_delivery: Installed effective via restart call `call_6ca8a0c1e7be4ce9bba830d3a473accd`. Complete Runtime Capsule `sha256:0a0efd2fb4518c7a92e5f0d3d0404ee9c7a8086f88e03a44b76e65362ed854f4` was built from canonical source `201da4f2de7d55a51ff7248d39846e57cd30137f`; schema-v2 manifest, darwin/arm64 target, 293 entries, declared entrypoint/app-server, cooperative supervision contract and deep strict codesign all passed before activation. Control revision `347444` records current `0a0efd2f...854f4`, previous `495185c9...5636d`, phase `running`, payload PID/PGID `52627`, no pending selection and no last failure; app-server PID `52633` runs from the same artifact root.
  next_action: Complete. Installed-effective evidence recorded.
  validation: Loaded metadata-only active lifecycle, loaded includeTurns authority, cold includeTurns authority and summary-without-turns tests PASS; target rustfmt check, `cargo check -p app-server`, debug app-server build, static dead-call/final-overlay check and diff check PASS. An unrelated fresh-loaded initialization-tools display assertion remains reproducibly failing and is queued for separate diagnosis.
  commit: `5e97e8fed1335bc51b6610ddbacdfed15401593b`

- id: performance-204-thread-list-live-overlay-ownership-discovery
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer only if implementation is approved
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_performance_discovery
  depends_on: canonical main `bc92d489d`; follows installed performance-201/203 and excludes their lifecycle/fallback-provider boundaries
  files: post-projection accepted `thread/list` rows through live lifecycle/status reconciliation and final `Vec<Thread>` assembly
  base_commit: bc92d489d
  status: canonical_merged_installed_effective
  objective: Identify at most one repeated O(accepted-page-payload) Thread or metadata clone/reconstruction in the post-projection live-overlay/reconciliation phase before final response assembly; otherwise return NO-GO.
  constraints: Read-only ownership/call trace for cold-only, loaded/running and `useStateDbOnly` paths. Exclude stored-row source/lifecycle/fallback-provider work, generic projector, history/Git lookup, store/page/cursor, protocol/schema and runtime architecture redesign.
  go_gate: GO requires a reachable production page, the same owned payload copied or rebuilt more than once without distinct consumers, a local consuming/borrowing fix, exact overlay/reconciliation ordering and deterministic structural coverage.
  invariants: Lifecycle/status authority, stale-turn handling, agent tree/metadata, notification/reconciliation order, page order/cursors, normal/metadata-only behavior, errors and wire schema remain exact.
  forbidden_paths: No cache, query/schema/store change, unsafe/shared mutable DTO, concurrency reduction, broad overlay API redesign or wall-clock-only evidence.
  discovery: GO. Final Threads are moved, not cloned. The one repeated payload is live-metadata cwd dedup: every evidence-bearing row clones its cwd into `seen`, including duplicates that are immediately dropped, then every unique cwd is cloned again into the owned result used across awaits.
  design: Change the helper-local dedup set to borrowed cwd keys with `seen.insert(cwd)`, retaining only the unique output `cwd.clone()` required across the later Git-read await. References remain helper-local and borrow from the still-live projections slice.
  before_after: Let L be rows with live metadata evidence and U their distinct cwd count. Cwd payload clones `L + U -> U`; cold-only rows remain zero. Do not claim whole-Thread clone savings.
  evidence: `Hash`/equality for references delegates to pointee value, so distinct `AbsolutePathBuf` allocations with equal paths still deduplicate by path. Final first-seen order and one Git read per unique cwd remain exact.
  rejected: Final Thread is moved; per-row GitInfo, preview Strings, notification lifecycle and later status clones each have independent owned consumers or belong to already excluded lifecycle semantics.
  pre_design_review: PASS. Fixed reviewer confirmed borrowed keys hash/compare by path value, stay entirely inside the synchronous helper, preserve evidence short-circuit and first-seen order, and require no explicit type annotation or new abstraction. The existing exact-cwd test can use two independently allocated equal paths to lock the contract.
  implementation: The helper now stores borrowed cwd keys in its temporary dedup set and clones only first-seen unique cwd values into the owned output. The existing exact-cwd test uses separately allocated equal paths and retains cold exclusion, first-seen order and per-row Git projection coverage.
  review: Fixed reviewer exact-diff final PASS with no blocking findings; value-based Hash/Eq, helper-local lifetime, short-circuit/order, fixture coverage and single-file scope match the approved design.
  merge: canonical main merge commit `b9feee17e`; PM exact-diff acceptance PASS.
  capsule_delivery: Installed effective via restart call `call_6ca8a0c1e7be4ce9bba830d3a473accd`. Complete Runtime Capsule `sha256:0a0efd2fb4518c7a92e5f0d3d0404ee9c7a8086f88e03a44b76e65362ed854f4` was built from canonical source `201da4f2de7d55a51ff7248d39846e57cd30137f`; schema-v2 manifest, darwin/arm64 target, 293 entries, declared entrypoint/app-server, cooperative supervision contract and deep strict codesign all passed before activation. Control revision `347444` records current `0a0efd2f...854f4`, previous `495185c9...5636d`, phase `running`, payload PID/PGID `52627`, no pending selection and no last failure; app-server PID `52633` runs from the same artifact root.
  next_action: Complete. Installed-effective evidence recorded.
  validation: Direct exact-cwd test, state-db-only live-running overlay and thread-list Git-info integration PASS; target rustfmt, `cargo check -p app-server`, debug app-server build and diff check PASS.
  commit: `5a2b38de2fa1d4122732df504ef8f584bcee2b70`

- id: performance-203-thread-list-fallback-provider-ownership-discovery
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer only if implementation is approved
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_performance_discovery
  depends_on: canonical main `9947ecaf4`; follows performance-201 but excludes lifecycle/source ownership already optimized
  files: `project_listed_threads` fallback model-provider ownership and the immediate stored-thread projector call only
  base_commit: 9947ecaf4
  status: canonical_merged_installed_effective
  objective: Determine whether `project_listed_threads` performs an avoidable fallback-provider String clone per accepted row, whether the value can be safely borrowed across the buffered futures, and whether row-local provider presence permits a still simpler conditional path; otherwise return NO-GO.
  constraints: Read-only ownership/lifetime trace for normal and `useStateDbOnly` list projection. Exclude stored-row source/lifecycle work, history/Git/live overlays, store query/page/cursor, protocol/schema and generic projector redesign.
  go_gate: GO requires a reachable O(accepted rows) allocation, proof that no future/consumer requires independent String ownership, a local lifetime-safe borrowing or conditional fix, exact fallback semantics and deterministic structural coverage.
  invariants: Provider selection/fallback for present, absent and empty values; concurrency/buffering; all wire fields, errors, page/order/cursors, normal/metadata-only behavior and diagnostics remain exact.
  forbidden_paths: No cache, leaked/static string, unsafe, schema/store/query change, broad projector signature redesign, concurrency reduction or wall-clock-only evidence.
  discovery: GO. `project_listed_threads` clones the configured fallback String once at method entry and again into every accepted-row async future. The projector only borrows it during its synchronous call; all later awaits/overlays ignore it. The buffered stream is collected locally and never spawned, while each future already borrows `self`.
  design: Borrow `self.config.model_provider_id.as_str()` for the method lifetime and copy that `&str` into each future; remove both the method-owned String clone and the per-row clone. Keep the generic projector signature and provider-selection logic unchanged. Do not duplicate a row-presence conditional in listing.
  before_after: Unconditional fallback String clone work `1 + N -> 0`; for reachable nonempty fallback values, temporary heap allocations/copies `1 + N -> 0`. Rows with empty stored provider still perform the one required `to_string()` for the wire-owned provider; rows with present provider still move it directly.
  truth_table: Nonempty stored provider always wins regardless of fallback; empty stored provider uses the fallback, including preserving empty fallback as empty. Normal and `useStateDbOnly` share this exact path.
  risk: Borrow is valid only because futures remain inside the local buffered collect and do not require `'static`; any future spawn/escape would require re-evaluation. Keep concurrency and helper ownership unchanged.
  pre_design_review: PASS. Fixed reviewer confirmed `buffered(...).collect().await` has no `Send`/`'static` requirement, all captures remain shared borrows, `move` can explicitly copy the `&str` and `&self`, and the projector should remain the sole provider authority. Exact-empty triggers fallback; whitespace counts as present. A single helper-level four-case table is sufficient.
  implementation: `project_listed_threads` now borrows the configured fallback provider as `&str` and explicitly captures the shared reference in the local async map, removing the outer and per-row owned String clones without changing buffering or projector authority. One direct four-case table locks stored-wins, whitespace, fallback and both-empty behavior.
  review: Fixed reviewer exact-diff final PASS with no blocking findings; borrow lifetime, shared `self` access, iterator laziness/concurrency, wire/error/diagnostic semantics and the truth table match the approved design.
  merge: canonical main merge commit `08ae35060`; PM exact-diff acceptance PASS.
  delivery: Batched with performance-201 in schema-v2/293-entry Runtime Capsule `sha256:495185c9dbe8eb44efd2a6fb74c39014e161195c64e841b3228a66682415636d`, built from canonical source `50cdb2943ab82decc4037a208734d935822f8b36`. Restart request `call_a4c74fd4a307438597128deb1e99e964` completed `committed_active`; control revision `347015` selects it as externalCurrent and active running launch, previous `sha256:505315ab184aa572c85d83dd147007cd735cc8d18c46c9704159ecac10c285d1`, payload PID/PGID `43017`, app-server PID `43025`, and null pendingSelection/lastFailure. Deep strict codesign PASS. Historical supervision remains degraded independently.
  next_action: None; installed effective.
  validation: Direct provider truth-table test, normal provider-filter integration and state-db-only integration PASS; target rustfmt, `cargo check -p app-server`, debug app-server build and diff check PASS.
  commit: `3029dc83042bc838a7e7dcac01861f5a7f9ed1dd`

- id: code-health-202-failed-turn-auto-retry-fixture-diagnosis
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer only if implementation is approved
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_test_contract_diagnosis
  depends_on: canonical main after performance-201 merge; test failure observed during performance-201 validation
  files: `thread_list_reports_system_error_idle_flag_after_failed_turn`, its mock response setup and the minimum retry/lifecycle contract helpers only
  base_commit: 85ffb8b3f
  status: canonical_complete_test_only
  objective: Determine whether the failed-turn thread-list integration is stale under durable retry semantics, whether it still protects a valid observable contract, and the smallest correct fixture/assertion repair; otherwise return NO-GO.
  constraints: Read-only diagnosis first. Distinguish production regression from single-response mock exhaustion. Trace the exact retry lifecycle and when persisted/list-visible SystemError or idle flags are observable.
  go_gate: GO requires a deterministic test-only repair that preserves the current durable auto-retry liveness contract and still validates a meaningful thread-list lifecycle invariant.
  invariants: Retryable failures continue automatically; no production retry count, backoff, lifecycle, persistence, list semantics or runtime code may change for a fixture repair.
  forbidden_paths: No production special-case, disabling retry, finite retry cap, sleeps/timing-only stabilization, weakening assertions without a replacement observable contract, or broad mock framework rewrite.
  diagnosis: GO. The test's retryable `server_error` no longer terminalizes the turn: runtime reconstructs from durable history and retries automatically, so waiting for an Error/SystemError is stale. The finite sequence mock exhausts on the first retry and panics. This is fixture/expectation drift, not a production regression.
  design: Test only. Replace the finite sequence with the existing gated streaming SSE helper: seed success, retryable failed response, then a successful recovery response held by a oneshot gate. Wait causally for request count >= 3, assert list is Active/Running while recovery is gated, release it, await TurnComplete, then assert Final/Completed with the recovered message.
  preserved_contract: Retryable failure never becomes terminal; the runtime retries without user resend; thread/list exposes the live in-flight state and then the recovered terminal result. Genuine persisted SystemError projection remains covered by direct lifecycle and performance-201 metadata tests.
  rejected: Finite repeated failures eventually exhaust or imply a retry cap; sleeps race recovery; changing to non-retryable bypasses the liveness contract; changing production retry semantics is forbidden; broad repeat-last mock behavior cannot terminate deterministically.
  pre_design_review: PASS. Fixed reviewer confirmed retryable classification cannot emit the old terminal error, the streaming helper counts only Responses POSTs, the third response is causally in-flight while its body gate is closed, and Active/Running then Final/Completed is the correct replacement contract. Explicitly set `supports_websockets=false` in the fixture to lock the three-call assumption.
  implementation: The single integration now uses seed success, retryable failed response and oneshot-gated recovery success. It waits for the third Responses POST, asserts Active/Running while recovery is in flight, releases the response, awaits TurnComplete and asserts Final/Completed with the recovered message. The fixture explicitly disables WebSocket transport.
  review: Fixed reviewer exact-diff final PASS; request-count/gate ordering, list observation timing, sender/shutdown lifecycle, explicit transport config and single-file scope have no blocking findings.
  merge: canonical main merge commit `79d4f1e47`; PM exact-diff acceptance PASS.
  next_action: Complete. Pure test-contract repair requires no Runtime Capsule delivery.
  validation: Target test PASS once during implementation and twice consecutively in final import state; performance-201 state-db-only metadata regression and live-running overlay integration PASS; target rustfmt and diff check PASS.
  commit: `27c20bb3b152bc918b84d3806305c6e49d599ee6`

- id: performance-201-thread-list-wire-projection-hotspot-discovery
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer only if implementation is approved
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_performance_discovery
  depends_on: canonical main `53c4f899a`; follows installed performance-200 but excludes its source-filter boundary
  files: accepted persisted/cold `thread/list` rows from post-store acceptance through wire Thread projection and live status/metadata overlay, plus direct tests only
  base_commit: 53c4f899a
  status: canonical_merged_installed_effective
  objective: Identify at most one repeated O(accepted-page-payload) deep clone, metadata reconstruction or complete projection after a stored row passes post-store filtering and before the final `Thread` response page is returned; otherwise return NO-GO.
  constraints: Trace normal and `useStateDbOnly` accepted-row paths. Exclude the performance-200 source-filter fix, ThreadStore/state-db query and page ownership, history/rollout fallback, Git metadata lookup, pagination/cursor, protocol/schema and loaded/live architecture redesign.
  go_gate: GO requires a reachable production page, the same owned accepted-row payload cloned or reconstructed more than once without distinct consumers, a local consuming/borrowing fix, exact field/overlay preservation and deterministic structural coverage.
  invariants: Page membership/order/cursors, cwd/source/model/provider/title/timestamps/status, agent metadata/tree/lifecycle overlays, normal versus `useStateDbOnly`, errors, diagnostics and wire schema remain exact.
  forbidden_paths: No cache, query/schema/index/cursor change, history load, Git redesign, live/persisted merge restoration, unsafe/shared mutable DTO, broad projector rewrite or wall-clock-only evidence.
  discovery: GO. Each accepted owned `StoredThread` currently deep-clones persisted `thread_status` into a retained reconciliation owner, while the generic projector independently clones the same status into an initial wire lifecycle that list-specific code unconditionally overwrites before any await or observation. The original row then drops.
  design: Replace only the retained clone with `stored_thread.thread_status.take()`. The retained owner receives the original value by move; the generic projector sees `None` and creates its cheap NotLoaded placeholder; list-specific cold normalization still clones the retained status into the identical final wire lifecycle. Do not modify the generic projector, cold helper, overlays or reconciliation.
  before_after: Every accepted row removes the retained status clone and the generic-projector status clone, while preserving the final cold-wire clone/construction; one temporary complete wire lifecycle projection -> 0. For payload-bearing variants whose cold normalization clones the payload, this is specifically three deep clones -> one.
  evidence: `project_listed_threads` owns `mut StoredThread`; the generic projected lifecycle is unconditionally replaced by `cold_thread_lifecycle_status(stored_lifecycle_status.clone())` before normal-only stats handling, async live overlays, reconciliation or response serialization. All later lifecycle decisions use the retained status and the overwritten cold wire value.
  risk: Normal history projection may transiently start from NotLoaded rather than the persisted lifecycle, but that value is already unobservable and unconditionally overwritten. Direct coverage must lock conflicting history lifecycle plus normal/`useStateDbOnly` equality so a future read inserted before overwrite cannot silently invalidate the proof.
  pre_design_review: PASS. Fixed reviewer confirmed the generic projected lifecycle is unconditionally overwritten before every await/observer/overlay, all non-lifecycle fields and history stats remain unchanged, retained reconciliation and final overlay inputs/order remain exact, and `take()` is the simplest sufficient solution. No production helper is justified.
  implementation: Accepted rows now move persisted `thread_status` into the retained reconciliation owner with `take()`. The generic projector receives `None`; its unobservable placeholder is still overwritten immediately by the unchanged list-specific cold lifecycle projection. The existing state-db-only integration now covers payload-bearing metadata SystemError against conflicting normal rollout lifecycle and the matching metadata-only path.
  review: Fixed reviewer exact-diff final PASS with no blocking findings; ownership, overwrite timing, live overlay/reconciliation authority, regression scope and unrelated churn all conform to the approved design.
  merge: canonical main merge commit `2df79b732`; PM exact-diff acceptance PASS.
  delivery: Batched with performance-203 in schema-v2/293-entry Runtime Capsule `sha256:495185c9dbe8eb44efd2a6fb74c39014e161195c64e841b3228a66682415636d`, built from canonical source `50cdb2943ab82decc4037a208734d935822f8b36`. Restart request `call_a4c74fd4a307438597128deb1e99e964` completed `committed_active`; control revision `347015` selects it as externalCurrent and active running launch, previous `sha256:505315ab184aa572c85d83dd147007cd735cc8d18c46c9704159ecac10c285d1`, payload PID/PGID `43017`, app-server PID `43025`, and null pendingSelection/lastFailure. Deep strict codesign PASS. Historical supervision remains degraded independently.
  next_action: None; installed effective.
  validation: New focused regression and live-running overlay integration PASS; `cargo check -p app-server`, debug app-server build and diff check PASS. Existing `thread_list_reports_system_error_idle_flag_after_failed_turn` reproducibly fails because durable auto-retry requests a second mock response that the unchanged single-response fixture does not provide; reviewer confirmed it is unrelated and should be repaired separately.
  commit: `2811f810e954ea7f2b7e86652e5d4b0d95df332c`

- id: performance-200-thread-list-persisted-page-hotspot-discovery
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer only if implementation is approved
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_performance_discovery
  depends_on: canonical main `ee5d1e275`; independent of pending performance-199 delivery
  files: persisted/cold `thread/list` page ownership, metadata projection and direct tests only
  base_commit: ee5d1e275
  status: canonical_merged_installed_effective
  objective: Identify at most one repeated O(page-payload) deep clone, metadata reconstruction or complete projection after ThreadStore/state-db returns an owned persisted page and before wire response construction; otherwise return NO-GO.
  constraints: Read-only trace of normal and `useStateDbOnly` persisted listing for one page. Exclude history/rollout fallback, loaded/live overlay redesign, Git metadata lookup already optimized in performance-191, schema, pagination cursor and store query changes.
  go_gate: GO requires a reachable production page, the same owned metadata payload copied or rebuilt more than once without distinct consumers, a local consuming/borrowing fix and deterministic structural coverage.
  invariants: Filtering/sort/cursor/page boundaries, cwd/source/model/provider/title/created/updated/status fields, agent tree/lifecycle overlays, `useStateDbOnly`, errors and wire schema remain exact.
  forbidden_paths: No cache, query/schema/index/cursor change, history load, Git lookup redesign, live/persisted merge restoration, unsafe/shared mutable DTO or wall-clock-only evidence.
  discovery: GO. `accepts_post_store_thread` clones `SessionSource` plus nickname/role/path metadata and builds a temporary enriched source for every examined row, but `source_kind_matches` only distinguishes source/subagent variants and never reads ThreadSpawn metadata. Accepted rows later perform the one necessary enriched-source reconstruction for the wire Thread.
  rejected: Wire source/top-level agent fields may be distinct consumers; lifecycle/id/query/cursor clones have separate consumers; store preview fallback, history and Git paths are outside scope.
  before_after: Filter-stage source reconstruction accepted rows 1 -> 0 before the unchanged wire reconstruction, rejected rows 1 -> 0; four explicit clone calls per examined row -> 0, with zero query/page/cursor or wire changes.
  design: In `accepts_post_store_thread`, pass `&thread.source` directly to `source_kind_matches` and retain the cwd predicate. Do not alter the projector or matcher contract.
  pre_design_review: PASS. Enrichment changes only ThreadSpawn payload fields while the matcher is variant-only, so direct borrowing is exact for filter results. Preserve source→cwd predicate order and the real wire enrichment. The only removed side effect is a warning from constructing a discarded enriched source for a rejected invalid-path row; accepted-row/wire diagnostics remain.
  implementation: `accepts_post_store_thread` now borrows `thread.source` directly for variant-only matching, removing the discarded enriched source and its source/nickname/role/path clones while retaining source→cwd short-circuit order and the accepted-row wire enrichment.
  review: Fixed reviewer exact-diff final PASS with no blocking findings. The variant-only matcher contract, ThreadSpawn payload independence, predicate order and retained wire enrichment are covered.
  merge: canonical main merge commit `8b9ecc2ec`; PM exact-diff acceptance PASS.
  delivery: Batched with performance-199 in schema-v2/293-entry Runtime Capsule `sha256:505315ab184aa572c85d83dd147007cd735cc8d18c46c9704159ecac10c285d1`, built from canonical source `f6a8ece199156a930f6449699a492aacf98c9297`. Restart request `call_d11ac5d4efef470caa7201bca6853664` completed `committed_active`; control revision `346600` selects it as externalCurrent and active running launch, previous `sha256:4618513199b859a4097afd3ee24e2e4415ef976c303820f28c0695cad2a67c9d`, payload PID/PGID `34950`, app-server PID `34954`, and null pendingSelection/lastFailure. Deep strict codesign PASS. Historical supervision remains degraded independently.
  next_action: None; installed effective.
  validation: Three direct post-store filter tests and eight related thread-list integrations PASS; `cargo check -p app-server`, debug app-server build, target rustfmt and diff check PASS. Dev tracked clean apart from the existing untracked artifacts directory.
  commit: `685adec6498079d732a91f09a2cdc85c908cc5b6`

- id: performance-199-thread-turns-pagination-structure-allocation-discovery
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer only if implementation is approved
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_performance_discovery
  depends_on: performance-198 NO-GO evidence; canonical main `e3f381ab2`
  files: `paginate_thread_turns` structural allocation/index selection and direct unit tests only
  base_commit: e3f381ab2
  status: canonical_merged_installed_effective
  objective: Determine whether the current O(H) `Vec<(usize, Turn)>` allocation and H shallow Turn moves can be replaced by index/range selection plus consuming drain/iteration without changing any cursor or ordering behavior; otherwise return NO-GO.
  constraints: Read-only. This is a structural allocation optimization, not a payload clone claim. Cover empty/default/clamped limits, Asc/Desc, forward/backward cursors, anchor exclusion, last page and invalid anchors.
  go_gate: GO requires an exact algebraic mapping from existing filtering/reversal to source indices and output order, zero extra O(H) allocation, no extra full sort/reverse, and a direct exhaustive table-test seam.
  invariants: Cursor bytes/format, anchor exclusion, next/backwards endpoints, more-available rules, page order, limit clamp, invalid-anchor errors and wire schema remain exact.
  forbidden_paths: No cursor/schema change, unsafe, cache/index, payload clone, history projection change, extra O(H) allocation or behavior approximation.
  discovery: GO. The keyed pagination Vec is not required: source index ranges and cursor endpoint indices can be computed from `n`, first matching anchor `a`, includeAnchor, direction and clamped limit before consuming the original Vec. Then only selected Turns are moved into one explicitly-sized page Vec; Desc reverses only the page.
  formulas: Asc start is 0/a/a+1 and selected `[s,min(s+L,n))`; next anchor is last selected when more remain, backwards is first selected. Desc exclusive end is n/a+1/a and selected `[e-min(e,L),e)` in reverse order; next anchor is the last output/source start when older items remain, backwards is first output/source e-1.
  before_after: Auxiliary allocations O(H) keyed Vec + O(P) page -> O(P) page only; shallow moves H+P -> P; Desc reverse H -> P. Payload clones/bytes remain 0 -> 0 and time remains O(H) due anchor scan/drop.
  pre_design_review: PASS. Formulas exactly match current Asc retain and Desc reverse+retain behavior. Preserve empty→parse→clamp→first-anchor validation order; compute cursor bytes from immutable source endpoints before consuming; use saturating/min arithmetic, explicit O(P) capacity and page-only reverse.
  implementation: Pagination now computes source `[start,end)` and cursor endpoint indices before consuming the owned Turn Vec, allocates only an explicitly sized O(P) response Vec, moves selected Turns once, and reverses only Desc pages. Empty/error/anchor/limit ordering remains exact.
  review: Fixed reviewer exact-diff PASS; Asc/Desc formulas, endpoint cursors, duplicate first-match and direct test scope have no blocking findings.
  merge: canonical main merge commit `d21f83d1d`; PM exact-diff acceptance PASS.
  delivery: Batched with performance-200 in schema-v2/293-entry Runtime Capsule `sha256:505315ab184aa572c85d83dd147007cd735cc8d18c46c9704159ecac10c285d1`, built from canonical source `f6a8ece199156a930f6449699a492aacf98c9297`. Restart request `call_d11ac5d4efef470caa7201bca6853664` completed `committed_active`; control revision `346600` selects it as externalCurrent and active running launch, previous `sha256:4618513199b859a4097afd3ee24e2e4415ef976c303820f28c0695cad2a67c9d`, payload PID/PGID `34950`, app-server PID `34954`, and null pendingSelection/lastFailure. Deep strict codesign PASS. Historical supervision remains degraded independently.
  next_action: None; installed effective.
  validation: Six direct pagination tests plus forward/backward, items-view and rollback invalid-anchor integrations PASS; `cargo check -p app-server`, debug app-server build, target rustfmt and diff check PASS.
  commit: `8656e2a9605f8c49ff59ec55a5055acc06b7524e`

- id: performance-198-thread-turns-page-ownership-hotspot-discovery
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer only if implementation is approved
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_performance_discovery
  depends_on: canonical main `826ab7a40`; follows installed owned cold projection but changes a later pagination boundary
  files: `thread/turns/list` final typed-turn pagination, cursor generation and direct tests only
  base_commit: 826ab7a40
  status: no_go_complete
  objective: Identify at most one deep clone or payload-sized allocation of final page Turns/items after the request already owns the complete projected Turn Vec and before wire response construction; otherwise return NO-GO.
  constraints: Read-only trace of Asc/Desc and forward/backward pagination after compaction/rollback/items-view projection. Exclude history load/projection, cursor format, protocol/schema, caching, indexing and page-prefetch redesign.
  go_gate: GO requires proof the selected page payload is cloned solely for the response while the source Vec has no later consumer, with exact cursor-anchor and ordering preservation plus a consuming local implementation.
  invariants: Cursor parsing/format/stability, invalid-anchor errors, Asc/Desc semantics, forward/backward cursors, page size, items-view projection, compaction/rollback result, errors and wire schema remain exact.
  forbidden_paths: No cursor/schema/index/cache change, no history projection change, no unsafe/shared mutable page, no extra full sort/reverse, no wall-clock-only evidence.
  discovery: NO-GO. `paginate_thread_turns` already accepts `Vec<Turn>` by value, consumes it with `into_iter`, and moves selected Turns into the response. Selected-page payload deep clones and duplicated payload bytes are both zero.
  rejected: Replacing the O(H) keyed tuple Vec with direct range/drain selection is a different structural-allocation optimization with nontrivial Desc/cursor endpoint proof, now tracked separately as performance-199.
  next_action: Closed without implementation/review/tests. Do not claim payload-clone savings in this pagination boundary.
  validation: ownership and Asc/Desc/cursor call trace complete; tracked clean; no tests/build required
  commit: none

- id: performance-197-cold-thread-turns-pagination-hotspot-discovery
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer only if implementation is approved
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_performance_discovery
  depends_on: canonical main `ba02d5157`; independent of pending performance-196 delivery
  files: cold/unloaded `thread/turns/list` persisted history acquisition, compaction-aware page projection and direct tests only
  base_commit: ba02d5157
  status: canonical_merged_installed_effective
  objective: Identify at most one repeated O(history-payload) full load, deep clone or complete projection of the same persisted history within one cold `thread/turns/list` request; otherwise return NO-GO.
  constraints: Read-only trace of one cold request, including cursor/page-size and compaction semantics. Exclude `thread/read`, loaded/live routing changes, protocol/schema, state-db freshness, rollout parser/recovery, caching and pagination redesign.
  go_gate: GO requires a reachable production request, identical payload work repeated without serving distinct page/compaction/error consumers, exact cursor and compact-boundary evidence, a simplest sufficient local fix and deterministic structural coverage.
  invariants: Persisted authority, rollout recovery/errors, chronological ordering, cursor stability, page size, compaction pruning/checkpoint semantics, absent/empty behavior and wire schema remain exact.
  forbidden_paths: No cache, borrowed response across await, parser/schema/index/recovery change, cursor format change, page prefetch, loaded/cold merge restoration or wall-clock-only evidence.
  discovery: GO. Cold `thread/turns/list` owns the authoritative `Vec<RolloutItem>` after its single persisted load, but Limited display projection immediately clones every retained item into a second full Vec before one typed Turn projection. The original cold Vec has no later consumer.
  rejected: Full parse/projection before pagination is currently required by rollback, compaction and cursor-anchor semantics; later pruning scans derive distinct facts; items-view projection and pagination serve different wire contracts.
  design: Add a shared owned Limited-normalization helper that stable-retains the existing predicate and performs identical legacy compact-summary synthesis. Preserve the borrowed builder for loaded/live and other callers by cloning then delegating. Add a cold-only owned turns-list reconstruction path and move items only after all awaits.
  before_after: Cold authoritative parse remains one; retained-item full-history deep clones 1 -> 0; extra full Vec allocation 1 -> 0; typed Turn projection remains one.
  pre_design_review: PASS. Keep borrowed and owned Limited filtering entrances separate so Full-only payloads are never needlessly cloned, but share one private legacy-compaction insertion helper. Add an owned display builder and make borrowed/owned turns-list reconstruction share the exact status-normalize, active-merge and latest-boundary prune tail. Move cold items only after lifecycle/status awaits.
  implementation: Cold turns-list now moves its owned rollout Vec into stable Limited filtering and one typed projection after all awaits. Borrowed and owned entrances share one legacy compact-summary insertion helper, while their reconstructions share the exact status-normalize, active-merge and latest-boundary prune tail. Loaded/live remains borrowed.
  review: Fixed reviewer final PASS after production dead-code visibility and rustfmt checks; no blocking findings or contract changes.
  merge: canonical main merge commit `43007e1c5`; PM exact-diff acceptance PASS.
  delivery: Batched with performance-196 in schema-v2/293-entry Runtime Capsule `sha256:4618513199b859a4097afd3ee24e2e4415ef976c303820f28c0695cad2a67c9d`, built from canonical source `4e655b07afdf0b1b594d735aceb4c01e1e6688f4`. Exact restart request `call_1b003943bad44ac692f2d78c6a2beb1e` completed `committed_active`; control revision `346310` selects the new release as externalCurrent and active running launch, previous `sha256:d2d05887fbb27a7092698b1f1ddbbcd4987441971db58a24f89f415d47318bff`, payload PID/PGID `29208`, app-server PID `29212`, and null pendingSelection/lastFailure. Deep strict codesign PASS. Historical supervision remains degraded independently.
  next_action: None; installed effective.
  validation: Owned/borrowed projection equality and focused compaction tests PASS; pagination, requested items view, cold store history and rollback cursor tests PASS; `cargo check -p app-server`, debug app-server build, target rustfmt and diff check PASS. Two unrelated pre-existing reconstruction assertions and one unchanged loaded initial-context fixture remain failing.
  commit: `8e6c072157e755be778b099d51d1a868b5041f18`

- id: performance-196-cold-thread-read-history-hotspot-discovery
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer only if implementation is approved
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_performance_discovery
  depends_on: canonical main `ae1be6529`; semantically separate from installed loaded/live projection optimization
  files: cold/unloaded `thread/read` persisted rollout load, typed projection and direct tests only
  base_commit: ae1be6529
  status: canonical_merged_installed_effective
  objective: Identify at most one repeated O(history-payload) deep clone, parse or full projection of the same immutable persisted history within one cold/unloaded `thread/read(includeTurns=true|false)` request; otherwise return NO-GO.
  constraints: Read-only discovery. Trace one authoritative cold request from persisted rollout/state facts to the wire response. Exclude loaded/live routing, lifecycle/provider redesign, schema, pagination, caching, state-db freshness policy, rollout format and recovery changes.
  go_gate: GO requires a reachable production cold request, identical payload-sized work repeated without serving separate audit/model/display consumers, exact includeTurns/error/recovery evidence, a simplest sufficient local fix and deterministic structural coverage.
  invariants: Persisted authority, rollout parse/recovery behavior, typed Turn/item ordering, active-item reconstruction, includeTurns absent-vs-present behavior, usage/errors and wire schema remain exact.
  forbidden_paths: No cache, borrowed response across await, shared mutable history, rollout/schema/index/recovery change, loaded/cold merge restoration, lifecycle/provider branch or wall-clock-only evidence.
  discovery: GO. The cold persisted view already performs one authoritative full history load/rollout parse and retains the owned `StoredThreadHistory.items` through typed turns/usage/lifecycle/stats projection, but drops it. `thread_read_response_inner` then calls `read_thread_history_items` and performs a second full load/parse solely to borrow the same items for run-config/restart-history projection.
  rejected: The upstream ensure/resume load serves independent materialization/config semantics; usage/lifecycle/stats scans produce distinct final facts; recorder-internal Value clones participate in summary/legacy/Compacted recovery.
  design: Return a private non-wire cold-view envelope carrying the first owned persisted items. Reuse its slice for response projections; loaded/live or unavailable-item paths retain the existing fallback. Do not borrow across await or change ThreadStore/protocol/schema/recovery APIs.
  before_after: Cold response-local full history loads/parses 2 -> 1; external cold includeTurns=true total including independent ensure path typically 3 -> 2. No deep clone added.
  pre_design_review: PASS. Use a private non-wire `ThreadReadView` envelope or equivalent. Cold reads preserve `history=None` as `persisted_items=None` so the existing fallback/error remains; loaded/live always return None. Holding the owned Vec across awaits is safe, but no item borrow may cross await. A single successful persisted snapshot for thread/run-config/restart projections is contract-compatible and more consistent.
  implementation: Added private `ThreadReadView` carrying optional owned persisted items. Cold view projections borrow the first history then move its items upward; loaded/live returns None. Response code reuses Some(items) under the original metadata condition and retains the old async fallback for None. History absence remains None, not an empty Vec.
  review: Fixed reviewer final PASS after visibility and deterministic test-scope refinements; no blocking findings, API/schema/parser/recovery unchanged.
  merge: canonical main merge commit `227fc2824`; PM exact-diff acceptance PASS.
  delivery: Batched with performance-197 in schema-v2/293-entry Runtime Capsule `sha256:4618513199b859a4097afd3ee24e2e4415ef976c303820f28c0695cad2a67c9d` from canonical source `4e655b07afdf0b1b594d735aceb4c01e1e6688f4`; restart and installed-state evidence are recorded under performance-197.
  next_action: None; installed effective.
  validation: Cold history reuse, unknown-role persisted fallback, and loaded/live focused tests PASS; `cargo check -p app-server` PASS; debug app-server build PASS; target rustfmt and diff check PASS.
  commit: `a6699ef8665c3cd3d6473d199a2c90ce00d8fa35`

- id: performance-195-rollout-writer-serialization-hotspot-discovery
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_performance_implementation
  depends_on: canonical main `e002c7447`; independent of pending loaded-read delivery
  files: `codex-rs/rollout/src/recorder.rs` ordinary pending-item write path and direct recorder tests only
  base_commit: e002c7447
  status: canonical_merged_installed_effective
  objective: Identify at most one repeated O(batch-payload) JSON serialization, byte copy or full RolloutItem clone of the same append batch before durable flush; otherwise return NO-GO.
  constraints: Read-only discovery. Trace one normal non-empty append batch and flush. Exclude durability policy, fsync/flush frequency, file format/schema, state-db indexing, compaction, recovery and cross-append buffering redesign.
  go_gate: GO requires a reachable production append, identical payload work repeated without serving separate durable/index consumers, exact partial-write/error/retry evidence, a simplest sufficient local fix and structural coverage.
  invariants: NDJSON bytes/order, append atomicity boundary, flush/durability semantics, file offsets, index updates, recovery behavior, errors and cancellation remain exact.
  forbidden_paths: No buffering-policy change, delayed flush, mmap/unsafe/shared mutable bytes, schema/index change, cross-batch cache, lifecycle change or wall-clock-only evidence.
  discovery: GO. `RolloutWriterState::write_pending_items_once` deep-clones every pending item before its sole JSON serialization. Ordinary non-Compacted items only borrow that clone and have no second consumer, while the original pending allocation is already retained for retry. Directly borrowing the ordinary pending item removes one O(payload) clone per item.
  rejected: The live canonical batch is retained until append success for metadata observation; recorder queue ownership must outlive the borrowed API; JSON String buffering/newline/write_all is the single required async sink path; compact-item cloning supports segment mutation and recovery; flush/index work is distinct.
  design: Add only an ordinary-item fast path that split-borrows writer mutably and the indexed pending item immutably across the existing serialization await, advancing on success. Preserve the existing cloned Compacted path byte-for-byte. Error leaves current item and suffix pending; successful prefix draining/order remain exact.
  pre_design_review: PASS. `writer` and `pending_items` are disjoint fields; ordinary serialization owns its JSON String before async write, so a split borrow across await is safe. Increment only after success and preserve existing prefix drain. Keep the Compacted clone/state machine unchanged. Do not add allocator/pointer hooks.
  implementation: Ordinary items now split-borrow the pending Vec and writer for the sole serialization await, advancing only after success. Compacted items retain the original clone/segment/summary/recovery path. Added two direct tests for ordered 2x1 MiB ordinary payload serialization and first-write failure/reopen retry without duplication.
  review: Fixed reviewer exact-diff PASS; no blocking findings, public API/schema/flush/index behavior unchanged, no test hook or unrelated churn.
  merge: canonical main merge commit `a7a7a1031`; PM exact-diff acceptance PASS.
  delivery: Batched with performance-194 in schema-v2/293-entry Runtime Capsule `sha256:d2d05887fbb27a7092698b1f1ddbbcd4987441971db58a24f89f415d47318bff`, built from canonical source `9122f7cf3bab9162e2239282d2fffc10c11ab333`. Exact restart request `call_2653cb5541cd408ea7b81a296ba6df47` completed `committed_active`; control revision `345968` selects the new release as externalCurrent and active running launch, with previous `sha256:a50a725aa62307e737121894dfbc063ce0b5a03fd9573f009c406e2ece7be544`, payload PID/PGID `22377`, app-server PID `22383`, and null pendingSelection/lastFailure. Deep strict codesign PASS. Historical supervision remains degraded independently.
  next_action: None; installed effective.
  validation: New ordinary tests PASS; three compact/recovery focused regressions PASS; `cargo check -p rollout` PASS; debug app-server build PASS; target rustfmt and diff check PASS. Full rollout suite 89/90 with unrelated pre-existing stale state-DB assertion failure reproduced alone.
  commit: `53570c93b72ede2bedfc25a0961a60439d248c06`

- id: performance-194-live-thread-read-snapshot-hotspot-discovery
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer only if implementation is approved
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_performance_discovery
  depends_on: canonical main `34caaed6e`; follows installed display-ownership tranche but changes no shared contract
  files: `codex-rs/app-server/src/request_processors/thread_processor/thread_read_activity_projection.rs` loaded `thread/read` typed-turn activity extraction and direct tests only
  base_commit: 34caaed6e
  status: canonical_merged_installed_effective
  objective: Identify at most one repeated full-display/history clone or O(items) projection of the same immutable live snapshot within one loaded-thread read request; otherwise return NO-GO.
  constraints: Read-only discovery. Trace authoritative live snapshot acquisition and one projection to each wire response. Exclude cold/persisted restore, lifecycle routing changes, schema, pagination, UI, caching and thread-provider redesign.
  go_gate: GO requires a reachable production request, identical payload-sized work repeated after one stable live snapshot, exact include-turns/active-item/usage/error evidence, a simplest sufficient existing-boundary fix and deterministic structural coverage.
  invariants: Loaded-thread authority, snapshot consistency and ordering, turns/items/active command/subscription state, presentation, token/context usage, includeTurns behavior, errors and wire schema remain exact.
  forbidden_paths: No borrowed response across await, shared mutable snapshot, cache, cold/live merge restoration, schema change, lifecycle/provider branch or wall-clock-only evidence.
  discovery: GO. After the necessary authoritative live snapshot clone and rollout-to-typed-Turn projection, `apply_runtime_activity_items_from_persisted_turns` deep-clones every projected Turn/ThreadItem, scans the clone to extract synthetic activity turns, removes those turns from the original, and discards the ordinary clones. This affects includeTurns true and false.
  rejected: The mutex-release snapshot clone is required; rollout-to-typed projection and stats/lifecycle/usage/subscription scans derive distinct facts; active command cloning from ordinary turns supplies a distinct response field; `thread/turns/list` has no selected clone and its compaction-aware clone lacks a narrow local seam.
  design: Keep the borrowed helper for restore/merge callers. On the loaded read path, take ownership of `thread.turns` with `mem::take`, stable-partition in one pass, move ordinary Turns back and synthetic items into their final active fields, then run the same exit reconciliation. Preserve absent-vs-present fields and encounter order.
  review: Pre-design GO/PASS. Use stable owned partition with separate presence flags, then preserve exit reconciliation order. The existing similarly named helper also has a cold persisted-read caller; that caller must remain on the borrowed path, and only the loaded/projected entry may use the new owned extraction.
  implementation: The loaded typed-display path now takes ownership of projected turns, stably partitions ordinary and synthetic activity turns, moves payloads into their final fields, and then runs the existing exit reconciliation. The cold persisted-read caller remains on the borrowed helper.
  review: Pre-design, exact-diff and final reviews all GO/PASS with no blocking findings.
  next_action: None; installed effective in Runtime Capsule `sha256:d2d05887fbb27a7092698b1f1ddbbcd4987441971db58a24f89f415d47318bff`.
  validation: owned partition tests 3 PASS; includeTurns regression PASS; `cargo check -p app-server` PASS; non-release app-server build PASS; target rustfmt and diff check PASS. Full app-server reported 539 PASS, 6 unrelated baseline failures and 1 ignored.
  commit: dev `7a21e2050038eb5713ce9cf2ac6dbf387f9cd36d`; canonical merge `0de2d7014`
  delivery: Batched with performance-195 in schema-v2/293-entry Runtime Capsule `sha256:d2d05887fbb27a7092698b1f1ddbbcd4987441971db58a24f89f415d47318bff` from canonical source `9122f7cf3bab9162e2239282d2fffc10c11ab333`; restart and installed-state evidence are recorded under performance-195.

- id: performance-193-tool-output-fanout-hotspot-discovery
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer only if implementation is approved
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_performance_discovery
  depends_on: canonical main `87422d136`; independent of pending Prompt handoff delivery
  files: `codex-rs/thread-service/src/session/events_history.rs` durable conversation-item display handoff and focused tests only
  base_commit: 87422d136
  status: installed_effective
  objective: Identify at most one avoidable O(tool-output) deep clone or serialization of the same completed tool result before its required durable/display/model-context consumers diverge; otherwise return NO-GO.
  constraints: Read-only discovery. Trace one successful native tool result and one error output only as needed. Distinguish required independent ownership for persisted event/history, model-visible context and client display. Exclude tool execution, ambiguous-side-effect reconciliation, external-agent protocol, schema changes and cross-turn caches.
  go_gate: GO requires a reachable production chain, a clone before ownership truly forks or a consumer that can borrow/move without changing ordering/durability, exact failure/retry evidence, a simplest sufficient local fix and structural regression coverage.
  invariants: Tool transaction call/output correlation and ordering, durable-before-follow-up barrier, display events, model-visible bytes, quarantine source mapping, retry/cancel, ambiguous side-effect handling and errors remain exact.
  forbidden_paths: No shared mutable output, Arc/Cow/schema retrofit, deferred durability, fake output, event/display suppression, external provider branch, state-machine change or wall-clock-only evidence.
  discovery: GO. `record_conversation_items_durable` owns a temporary `Vec<RolloutItem>`, borrows it for append and flush, then `append_display_rollout_items(&items)` deep-clones the full tool output into long-lived display before a separate required ContextManager projection. The writer retains nothing, so after the durability barrier the owned vector can be moved into display and eliminate exactly one O(tool-output) copy.
  rejected: Writer serialization is borrowed and not retained; ContextManager is a distinct truncating model-visible projection; call metadata clones are not payload-sized; consolidating display and model history would mix audit/replay with provider context.
  design: Keep the existing borrowed display helper for other callers. Add the narrowest owned display handoff for this durable path: apply retractions and presentation while borrowing the owned vector, then extend display by value. Preserve append -> flush -> display -> ContextManager -> usage ordering and all failure gates.
  review: Pre-design GO/PASS. Writer retains no payload after append/flush; retraction and presentation only borrow and create their own state. The owned helper must hold the display lock continuously, preserve display-before-presentation lock order, update borrowed projections before moving items, and remain unreachable on durability failure.
  implementation: The durable conversation path now moves its owned rollout vector into display after append and flush, while retaining the borrowed helper for other callers. Retraction and presentation are updated under the existing lock order before the value move.
  review: Pre-design, exact-diff and final reviews all GO/PASS with no blocking findings.
  next_action: None; installed effective in Runtime Capsule `sha256:a50a725aa62307e737121894dfbc063ce0b5a03fd9573f009c406e2ece7be544`.
  validation: two targeted owned-display tests PASS; `cargo check -p thread-service` PASS; non-release app-server build PASS; target rustfmt and diff check PASS. Full thread-service remains blocked by the unrelated subtree-delete stack overflow.
  commit: dev `77747271db3717a5d045c1859ccf9fff957910b5`; canonical merge `25ecf3e5c`
  capsule_delivery: Built from canonical `c8c229eed83cedec7e19805fc12aeedd5e9a4f27`; Launcher committed active; payload PID 13277 and app-server PID 13282 run from the selected artifact; schema v2 with 293 entries; deep codesign and executable checks PASS. `pendingSelection` and `lastFailure` are null. Control retains a separate degraded supervision diagnostic for historical untracked Computer Use residual processes; it did not block this committed activation.

- id: performance-192-outbound-history-projection-hotspot-discovery
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer only if implementation is approved
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_performance_discovery
  depends_on: canonical main `807875de7`; independent of installed memory/listing tranches
  files: `codex-rs/thread-service/src/session/turn.rs` normal-turn Prompt to model-service request ownership handoff and direct tests only
  base_commit: 807875de7
  status: installed_effective
  objective: Identify at most one repeated full-history `Vec<ResponseItem>` deep clone, serialization or equivalent O(history) projection within one normal outbound model request before mutation; otherwise return NO-GO.
  constraints: Read-only discovery. Trace one normal request and, only as needed, the WebSocket incremental suffix branch. Exclude compaction implementation, persisted rollout/display history, provider behavior, transport body serialization already addressed by tranche 185, and cross-turn caches.
  go_gate: GO requires a reachable production chain, the same immutable logical history projected more than once, exact ownership/source-sidecar/error/retry evidence, a simplest sufficient existing-boundary fix and structural regression coverage.
  invariants: Prompt bytes/items and ordering, Responses compatibility filtering/transforms, quarantine atomic call+output exclusion, source-sidecar alignment, `previous_response_id` suffix slicing, token accounting, retry/cancel and errors remain exact.
  forbidden_paths: No shared mutable history, durable/cross-turn cache, schema/prompt change, quarantine heuristic, provider-specific shortcut, compaction/state-machine change or wall-clock-only evidence.
  discovery: GO. Each outer retry owns a freshly built `Prompt`; `try_run_sampling_request` borrows it only to deep-clone `prompt.input` into an owned `TurnModelRequest`, and the caller never uses the Prompt again. The adapter then moves that request into model-service. Passing Prompt by value removes one full O(history) clone before formatting while retaining the necessary ContextManager snapshot and model-service formatting/retry ownership.
  rejected: `ContextManager::clone_history` is the required stable snapshot across awaits; model-service formatting clones generate actual outbound items/source sidecars and preserve retry/fallback ownership; WebSocket request cloning preserves the incremental baseline; the defensive compatibility pass lacks a typed prepared-state boundary and is not a local safe deletion.
  design: Change the try-request input from `&Prompt` to owned Prompt and move input/tools/instructions/schema into the existing request DTO. Do not modify ContextManager, provider formatting, compatibility transforms, source sidecars, WebSocket suffix logic, retry/cancel or transport APIs. Add a large-string pointer-identity test at the narrow Prompt-to-request ownership seam while retaining existing sidecar/quarantine/suffix tests.
  review: Pre-design GO/PASS. Each outer retry owns a fresh Prompt, and request-start/error/telemetry/retry/fallback code does not need the old value. Move every mapped field exactly; retain all ContextManager and model-service ownership.
  implementation: `TrySamplingRequest` now owns Prompt and moves every mapped field into `ResponsesModelRequest`; the normal outbound attempt no longer deep-clones the full input vector at this DTO handoff.
  review: Pre-design, exact-diff and final reviews all GO/PASS with no blocking findings.
  next_action: None; installed effective in Runtime Capsule `sha256:a50a725aa62307e737121894dfbc063ce0b5a03fd9573f009c406e2ece7be544`.
  validation: targeted 1 MiB pointer-identity/mapping test PASS; `cargo check -p thread-service` PASS; non-release app-server build PASS; target rustfmt and diff check PASS. Full thread-service compiled but aborted in an unrelated agent subtree-delete test with stack overflow/SIGABRT.
  commit: dev `088d0715facfb9f9135ddc2a8e6bef361080df10`; canonical merge `8d30a41e9`
  capsule_delivery: Built from canonical `c8c229eed83cedec7e19805fc12aeedd5e9a4f27`; Launcher committed active; payload PID 13277 and app-server PID 13282 run from the selected artifact; schema v2 with 293 entries; deep codesign and executable checks PASS. `pendingSelection` and `lastFailure` are null.

- id: performance-191-thread-list-metadata-hotspot-discovery
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer only if implementation is approved
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_performance_discovery
  depends_on: canonical main `c1dec5a35`; independent of pending memory-service Capsule delivery
  files: `codex-rs/app-server` and immediate state-db/thread-service boundaries used by `thread/list` with `useStateDbOnly: true`
  base_commit: c1dec5a35
  status: installed_effective
  objective: Identify at most one reachable per-thread O(history) read/deserialize/projection or avoidable N+1 metadata operation on the metadata-only `thread/list` navigation path; otherwise return NO-GO.
  constraints: Read-only discovery. Trace the exact request flag through handler and storage/runtime boundaries. Exclude `thread/read`, loaded conversation snapshots, UI changes, schema changes, caching, pagination redesign and lifecycle/state-machine work.
  go_gate: GO requires a normal production caller, measured/structural repeated work proportional to history or thread count, exact ordering/filter/error evidence, a simplest sufficient existing-boundary fix and deterministic regression coverage.
  invariants: Thread selection/filtering, ordering, pagination cursor, cwd/project grouping, agent tree/lifecycle metadata, loaded status, errors and wire response remain exact.
  forbidden_paths: No durable cache, response/schema change, full list rewrite, provider-specific branch, lifecycle mutation, speculative prefetch or wall-clock-only evidence.
  discovery: GO. The StateDbOnly store path does not load or fall back to rollout history, but app-server projection invokes `live_thread_git_info(&thread.cwd)` once for every row with live metadata evidence. For L live rows across U distinct exact cwd values this repeats Git repo discovery/metadata collection L times instead of at most U times. The narrow fix is page-local exact-cwd deduplication before the existing bounded ordered collector, followed by map lookup while applying each row projection.
  rejected: History fallback is already gated off; legacy thread-name lookup is one batch scan and required for wire compatibility; per-thread lifecycle reads represent distinct state and would require a broader runtime API.
  design: Preserve store and projection row order, lifecycle reads, pagination/cursors, overlay gate and wire fields. Plan distinct live cwd values in first-occurrence order, collect Git info once per cwd with the existing concurrency bound, then clone the result into matching live rows. No cache or runtime/schema change.
  review: Pre-design GO/PASS. Deduplicate only exact normalized/non-canonicalized `AbsolutePathBuf` values, cache both Some and None, retain bounded collection and original row application order, and never plan or overwrite cold-row Git metadata. A shared page-local snapshot for same-cwd live rows is the only intended observable change.
  implementation: `project_listed_threads` now preserves per-thread lifecycle projection but plans Git metadata reads once per distinct exact live cwd, caches Some and None results, and applies them in original row order. Cold rows retain persisted Git metadata.
  review: Pre-design, exact-diff and final reviews all GO/PASS with no blocking findings.
  next_action: None; installed effective in Runtime Capsule `sha256:287e92a34a86e7717078ef38a3734d78ac7acea7c900284a5d6d550e2e6eb4c3`.
  validation: targeted dedupe test PASS; `cargo check -p app-server` PASS; non-release app-server binary build PASS; target rustfmt and diff check PASS. Full app-server compiled but retained two stable unrelated baseline failures in turn reconstruction injected-context/compaction tests.
  commit: dev `25554fac50479be85177f019ffe28116bb4d3a2f`; canonical merge `bf5382277`
  capsule_delivery: Built from canonical `736d3080090e7e08bd0f0dc31e6406d0c45432bf`; Launcher committed active; payload PID 8251 and app-server PID 8257 run from the selected artifact; schema v2 with 293 entries; deep codesign and executable checks PASS. `pendingSelection` and `lastFailure` are null. Control retains a separate degraded supervision diagnostic for historical untracked Computer Use residual processes; it did not block this committed activation.

- id: performance-190-memory-consolidation-input-hotspot-discovery
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer only if implementation is approved
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_performance_discovery
  depends_on: canonical main `66e9a0152`; independent of installed transport/plugin batches
  files: `codex-rs/memory-service/src/write/phase1.rs` only
  base_commit: 66e9a0152
  status: installed_effective
  objective: Identify at most one repeated deep clone, serialization or full prompt/history projection of the same immutable consolidation payload within one normal memory stage request; otherwise return NO-GO.
  constraints: Read-only discovery. Exclude startup claim/lifecycle state, scheduling, persisted memory schema, model/provider behavior, app-server projection and cross-stage/cross-turn caches.
  go_gate: GO requires a reachable production stage chain, identical O(payload) work repeated before mutation, exact ownership/retry/error evidence, a simplest sufficient existing-boundary fix and focused structural regression coverage.
  invariants: Stage selection/order, prompt/model-visible bytes, token accounting, retries/cancellation, persisted memory content, claim/release lifecycle and errors remain exact.
  forbidden_paths: No durable cache, shared mutable buffer, schema/prompt wording change, stage fusion, lifecycle/state-machine change, provider-specific branch or wall-clock-only evidence.
  discovery: GO for Stage 1 only. `job::sample` owns `Vec<RolloutItem>` and only borrows it once for serialization; the serializer then deep-clones every retained `ResponseItem` or user-message content before its sole `serde_json::to_string`. The vector is dead after this call, so consuming it and moving retained items/content removes one O(payload) deep copy without changing the logical JSON. Stage 2 is NO-GO because `raw_memories.clone()` preserves selected outputs for the asynchronous completion/persistence handler after spawn and is not duplicate request projection.
  design: Change the serializer and sanitizer to consume owned values with `into_iter`; move retained non-message/non-user items directly and reconstruct user messages by moving retained content. Keep filtering, ordering, redaction, serialization, prompt construction, truncation and all error mapping exact. Add a pointer-identity test for a retained large String plus retain existing exact parsed/filter/redaction assertions.
  review: Pre-design GO/PASS. Reviewer confirmed the owned vector dies after the single production serializer call, value-consuming matches preserve fields/serde behavior, and the structural test should combine an excluded fragment with a 1 MiB retained InputText and assert bytes plus buffer pointer identity.
  implementation: Stage 1 now moves the owned rollout vector through filtering and serialization; retained items and user content are moved instead of deep-cloned. Stage 2 and runtime/app-server paths were unchanged.
  review: Pre-design, exact-diff and final reviews all GO/PASS with no blocking findings.
  next_action: None; installed effective in Runtime Capsule `sha256:287e92a34a86e7717078ef38a3734d78ac7acea7c900284a5d6d550e2e6eb4c3`.
  validation: pointer ownership test PASS; serializer tests 2 PASS; memory-service full 65 PASS; `cargo check -p memory-service` PASS; target rustfmt and diff check PASS
  commit: dev `feda94356608c9270832e9211dd93bb70afead11`; canonical merge `3330cc966`
  capsule_delivery: Built from canonical `736d3080090e7e08bd0f0dc31e6406d0c45432bf`; Launcher committed active; payload PID 8251 and app-server PID 8257 run from the selected artifact; schema v2 with 293 entries; deep codesign and executable checks PASS. `pendingSelection` and `lastFailure` are null.

- id: code-health-189-curated-http-helper-duplication-audit
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_code_health_discovery
  depends_on: canonical main `3dff915fa`; performance-186 already centralized only the owned-byte success/error finish boundary
  files: `codex-rs/plugin-service/src/remote/curated_startup_sync.rs` GitHub/public text/bytes HTTP helpers and direct tests only
  base_commit: 3dff915fa
  status: installed_effective
  objective: Determine whether curated GitHub/public text and bytes helpers duplicate one coherent private HTTP execute/status/error boundary that can be shared while preserving their request construction and output decoding differences; return one GO candidate or NO-GO.
  constraints: Read-only discovery. Exclude archive extraction, fallback orchestration, retry policy, manifest loading, public APIs, transport-client internals and the success-body move fixed by performance-186.
  go_gate: GO requires materially duplicated production code, exact request/header/context/error equivalence, a private helper that deletes duplication without generics/callback complexity exceeding the removed code, and focused existing-path coverage.
  invariants: GitHub auth/accept headers, public request headers, URL/context error text, status handling, bytes/text UTF-8 behavior, fallback order, cancellation and returned data remain exact.
  forbidden_paths: No generic fetch framework, trait/public API change, boxed callbacks, behavior normalization between text and bytes, retry movement or speculative abstraction.
  audit_decision: GO. Four reachable GitHub/public text/bytes helpers duplicate the same execute await, transport-error formatting, status gate and lossy non-2xx body error formatting. Request construction and successful text-versus-bytes decoding are the only real differences.
  before_after_ownership: Before, each helper owns and repeats the full Request-to-successful-Response gate. After, one private async helper executes an already-built Request, preserves exact error mapping and moves a successful Response to the typed caller; text callers still create one lossy String and bytes callers one exact Vec.
  implementation_shape: Add private `execute_fetch_response(http_client, request, url, context) -> Result<Response, String>`. Keep `github_request`/`public_request`, timeouts/headers and success decoding in callers. Narrow performance-186's synchronous finish helper to success-only pointer observation and direct Vec move; retain its structural test and move exact error tests to the shared response gate.
  forbidden_extension: No generic decoder, callback, enum, trait/public API, fallback move or unified text/bytes result type.
  predesign_review: PASS. The shared async helper may only execute the owned Request, map the existing transport error, reject non-success with the exact lossy body error and return an untouched owned Response. Request constructors and successful text/bytes decoding remain explicit in callers. Response/Bytes ownership, cancellation point and error timing are unchanged; do not extract a decoder.
  next_action: Complete; installed in Runtime Capsule `sha256:d00bd564221e0e2ac0a4a107d5f339665f8ff32866614ae7324a8f0501095876`.
  validation: Fixed reviewer implementation and final reviews PASS. Focused startup-sync 19/19 and full plugin-service 214/214 tests PASS; crate check and diff check PASS. Constructor facts, successful text/bytes decoding, performance-186 pointer identity, exact non-2xx lossy errors and exact transport prefixes are covered with a narrow direct HttpClientApi stub. Cargo.lock clean.
  commit: dev `9d3494195adf7bbda52d39e3679362699e3eb69a`; canonical merge `f83e127fe8060eebe0bac9e70dbed70383724735`; installed_effective

- id: code-health-188-transport-execute-stream-duplication-audit
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_code_health_discovery
  depends_on: canonical main `beb52d84a`; performance-185 fixed request-body serialization without changing execute/stream response contracts
  files: `codex-rs/transport-client/src/transport.rs` execute/stream request dispatch and response metadata/error mapping only
  base_commit: beb52d84a
  status: installed_effective
  objective: Determine whether execute and stream duplicate one coherent request-dispatch or response-metadata/error-mapping boundary that can be shared without obscuring their buffered-versus-streaming distinction; return one GO candidate or NO-GO.
  constraints: Read-only discovery. Exclude request JSON preparation already optimized by performance-185, stream body buffering, retry ownership, protocol/schema changes, telemetry/redaction changes and public transport trait redesign.
  go_gate: GO requires materially duplicated production logic with identical ordering/error semantics, a private single-purpose helper that reduces drift and code without new state/abstraction layers, and focused execute/stream parity coverage.
  invariants: Trace timing/content, builder/send timing, URL/status/header/body handling, error mapping, streaming chunk order/backpressure, cancellation and public API remain exact.
  forbidden_paths: No generic transport framework, trait expansion, response buffering, retry movement, async callback abstraction, macro or speculative reusable layer.
  audit_decision: GO. `ReqwestTransport::execute` and `stream` duplicate the same pre-response dispatch chain: TRACE gating/non-JSON logging, optional method/URL trace context, original URL capture, request build with identical JSON observer and send/error mapping. Real buffered-versus-streaming semantics begin only after send returns.
  before_after_ownership: Before, each public method independently owns an identical 11-line Request-to-reqwest::Response dispatch block. After, both move Request into one private async `dispatch` helper that returns the untouched response plus original URL; each caller still exclusively owns and processes the response body using its existing distinct path.
  implementation_shape: Extract only a private single-purpose async dispatch helper. Keep status/header capture, final URL, buffered bytes, streaming chunks and non-success body decoding in the original public methods.
  rejected_scope: Do not combine response metadata or HTTP error mapping: execute captures final URL and uses buffered bytes/strict UTF-8 while stream uses response text and exposes a live bytes stream. Sharing those would require callbacks/enums and obscure real ownership differences.
  predesign_review: PASS. Private async dispatch may own Request, create owned trace context before moving it, preserve exact TRACE-to-original-URL-to-build-to-send/map_error order and return the untouched owned response plus original URL. It must not read status, headers or body; the observer does not cross await and the send cancellation point remains unchanged.
  next_action: Complete; installed in Runtime Capsule `sha256:d00bd564221e0e2ac0a4a107d5f339665f8ff32866614ae7324a8f0501095876`.
  validation: Fixed reviewer implementation and final reviews PASS. Focused transport tests 3/3; full transport-client 19 unit plus 10 integration tests PASS; crate check and target rustfmt check PASS. Tests cover JSON/raw/none parity, redirect/original-vs-final URL and UTF-8 error differences, plus controlled chunk release proving stream returns without buffering and preserves order. Cargo.lock clean.
  commit: dev `37868d75d0c380cb6586f3a6846bc0b51d47b49a`; canonical merge `6ee1ef66fa01688cbb65d32326bc5933b0b6bbee`; installed_effective

- id: performance-187-curated-archive-extraction-hotspot-discovery
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer only if implementation is approved
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_performance_discovery
  depends_on: canonical main `e0402b34e`; follows performance-186 in the same curated startup-sync ownership chain
  files: `codex-rs/plugin-service/src/remote` curated archive bytes-to-extraction boundary and direct tests only
  base_commit: e0402b34e
  status: no_go_complete
  objective: Identify at most one repeated full archive-buffer clone, decompression input projection, path-list materialization or byte-identical parse within one curated startup sync extraction; otherwise return NO-GO.
  constraints: Read-only discovery. Exclude HTTP fetch ownership fixed by performance-186, marketplace/plugin manifest loading, network retry/fallback policy, filesystem transaction semantics, protocol/schema changes and cross-request caches.
  go_gate: GO requires a reachable production extraction path, repeated O(archive-size or entry-count) work on identical immutable data, exact filesystem/error/lifetime evidence, a simplest sufficient existing-boundary fix and focused structural regression coverage.
  invariants: Archive bytes and supported formats, entry order/path sanitization, extraction content/mode, temp/rename/cleanup atomicity, fallback ordering, errors, cancellation and installed plugin results remain exact.
  forbidden_paths: No unsafe path handling, streaming/network redesign, persistent archive cache, relaxed validation, changed temp-directory semantics, new public API or wall-clock-only evidence.
  audit_decision: NO-GO. Both GitHub and backup paths pass one owned archive Vec by reference into `Cursor<&[u8]>`; ZipArchive parses central-directory metadata once, visits each entry once and streams each entry once to disk. There is no second archive buffer, entry list, decompression input projection or byte-identical parse.
  closest_candidates: `enclosed_name()` plus top-level stripping performs two semantically different per-path traversals; merging them risks weakening path safety. Re-reading `.git/HEAD` after extraction is the first semantic parse and intentionally observes the landed tree. Repeated `create_dir_all` calls preserve idempotent filesystem/error timing and deduplicating them would add state.
  next_action: Close without implementation/review/tests and pause this extraction sub-area.
  validation: Read-only production/caller/test inspection completed on clean checkout; no files changed and no commands beyond inspection were run.
  commit: none

- id: performance-186-transport-response-body-hotspot-discovery
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_performance_discovery
  depends_on: canonical main `1cb642937`; independent of installed performance-185 request-body optimization
  files: `codex-rs/plugin-service/src/remote/curated_startup_sync.rs` HTTP archive response byte ownership and direct startup-sync tests only
  base_commit: 1cb642937
  status: installed_effective
  objective: Identify at most one repeated full response-body clone, UTF-8 conversion, serialization or owned projection within a single execute/stream success or error path, with measurable structural benefit; otherwise return NO-GO.
  constraints: Read-only discovery. Exclude request preparation, retry state machines, stream framing/backpressure redesign, telemetry/redaction changes, protocol/schema changes and cross-attempt caches.
  go_gate: GO requires a reachable production path, byte-identical immutable response payload work repeated within one attempt, exact error/status/stream/lifetime evidence, a simplest sufficient existing-boundary fix and focused regression coverage.
  invariants: Response bytes, status/headers, error type/message/body, streaming chunk order/backpressure, retry classification, telemetry/redaction, cancellation and provider-visible behavior remain exact.
  forbidden_paths: No buffering a streaming success body, changing error truncation/decoding policy, hiding response content, schema/API redesign, persistent cache or wall-clock-only evidence.
  audit_decision: GO. `fetch_github_bytes` and isomorphic `fetch_public_bytes` each convert one aggregated immutable `Response.body: Bytes` to an owned `Vec<u8>`, then clone the complete Vec again on the success return path with `Ok(body.to_vec())`.
  before_after_ownership: Before, every successful curated archive response performs the necessary Bytes-to-Vec ownership conversion plus a second byte-identical full Vec clone. After, the existing Vec moves directly to the caller with `Ok(body)`, reducing full body copies from two to one without changing the response or archive boundary.
  implementation_shape: Mechanically replace only the two successful `Ok(body.to_vec())` returns with `Ok(body)`; keep status checks, error-body decoding, response aggregation and archive extraction unchanged.
  scope_resolution: The duplicate is in the immediate plugin-service consumer rather than transport-client itself. This remains within the original direct-consumer discovery boundary, but implementation scope is explicitly narrowed to the two startup-sync helpers and their existing tests.
  predesign_review: Production change PASS. Existing success/error behavior tests are insufficient to detect a reintroduced second Vec clone; implementation must add a test-only synchronous observer at the first Bytes-to-Vec ownership boundary and prove the returned success Vec retains that allocation. Do not compare against the original Bytes pointer or use regex, timing or a global allocator.
  next_action: Complete; installed in Runtime Capsule `sha256:d00bd564221e0e2ac0a4a107d5f339665f8ff32866614ae7324a8f0501095876`.
  validation: Fixed reviewer implementation and final reviews PASS. Focused curated-startup-sync tests PASS; `cargo check -p plugin-service` PASS; diff check PASS. Empty and 1 MiB pointer-identity tests prove the successful return reuses the first owned Vec allocation; exact valid/invalid UTF-8 error tests preserve failure semantics. Cargo.lock clean.
  commit: dev `912db286627530ab71cd37987cb4b0f1ee348c12`; canonical merge `58586c0e70e25ea8d015c4e8cb06d317cc5913db`; installed_effective

- id: performance-185-transport-request-body-hotspot-discovery
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_performance_implementation
  depends_on: canonical main `d42112b1c`; independent of performance-180 through 183
  files: transport-client normal HTTP/WS request body serialization, telemetry and send preparation only
  base_commit: d42112b1c
  status: installed_effective
  objective: Identify at most one repeated serialization or full request-body copy of the same immutable payload within one transport attempt, with a narrow transport owner and measurable structural benefit; otherwise return NO-GO.
  constraints: Read-only discovery. Exclude model-service prompt/request construction, provider compatibility transforms, protocol/schema changes, retries across attempts and telemetry/redaction behavior changes.
  go_gate: GO requires a reachable production send chain, byte-identical payload work repeated in one attempt, exact telemetry/redaction/lifetime ownership evidence, a simplest sufficient existing-boundary fix and focused regression coverage.
  invariants: Wire bytes, headers, telemetry/redaction, retry/idempotency, streaming/WS framing, errors and cancellation remain exact.
  forbidden_paths: No provider/protocol redesign, cross-attempt cache, hidden telemetry reduction, body format change, streaming semantic change or wall-clock-only evidence.
  audit_decision: GO. With TRACE enabled, transport serializes the same immutable JSON Value once to a String for logging and again to a Vec for send/compression within a single HTTP execute/stream attempt.
  before_after_ownership: Before, TRACE JSON requests perform two complete serializations and hold roughly two full output buffers before send. After, request preparation serializes once, synchronously exposes the uncompressed bytes to TRACE, then moves the same buffer into raw send or Zstd compression. Serialization count falls from two to one and transient full JSON storage from roughly 2J to J.
  implementation_shape: Add a narrow synchronous JSON-bytes observer at the existing request body preparation boundary; preserve the existing preparation API as a no-op wrapper. Transport build supplies the TRACE observer only when enabled. Raw/None paths and PreparedRequestBody remain unchanged.
  invariants: Exact trace text and timing before compression/header errors, uncompressed wire bytes, Zstd output/headers, custom Content-Encoding conflict, telemetry/redaction, retries, streaming and cancellation remain exact.
  blocker_resolution: Discovery ran on owner_main. Owner_dev implemented on canonical base `d42112b1c` and reused fixed reviewer `/self/owner_dev/reviewer`.
  predesign_review: PASS. Serialize JSON once with `to_vec`, synchronously borrow those uncompressed bytes for the existing TRACE target before compression and Content-Encoding conflict checks, then move the same Vec into raw send or Zstd. The observer must not be async, retain/clone bytes, build a String or reserialize; each retry attempt still prepares independently.
  next_action: Complete; installed in Runtime Capsule `sha256:d428da919701932dce466d64dadc82351d40a44d731b20db12000ecd6f268c34`.
  validation: Implementation review PASS. `rustfmt --edition 2024` on both changed files (stable-only imports_granularity warning); `cargo test -p transport-client-types --features body-compression` 7/7; `cargo test -p transport-client` 16/16; checks for both crates PASS; `git diff --check` PASS. Cargo.lock restored clean.
  commit: dev `d7fd6585e19a1b307673a7bc27e95711b3fd541a`; canonical merge `c2d2d314bfbcf0c06235715f21eeb7273b490029`; installed_effective

- id: performance-184-agent-event-projection-hotspot-discovery
  owner: /self/owner_main
  reviewer: pending only if implementation is approved; fixed reviewer lifecycle currently unavailable
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: main
  task_type: bounded_read_only_performance_discovery
  depends_on: canonical main `df3754c87`; independent of performance-180 through 183
  files: `codex-rs/agent-runtime` pending-input/event projection and delivery preparation only
  base_commit: df3754c87
  status: no_go_complete
  objective: Identify at most one repeated deep clone, serialization or full event payload projection within a single pending-input delivery, with a narrow agent-runtime owner and measurable structural benefit; otherwise return NO-GO.
  constraints: Read-only discovery. Exclude lifecycle/state-machine changes, app-server thread read, command output construction, protocol/schema changes and durable event semantics.
  go_gate: GO requires a reachable production delivery chain, identical immutable payload work repeated within one delivery, exact ordering/durability/lifetime evidence, a simplest sufficient existing-boundary fix and focused regression coverage.
  invariants: Pending-input ordering, typed source metadata, wake behavior, persisted/model-visible content, cancellation and child/command/event semantics remain exact.
  forbidden_paths: No event schema redesign, lifecycle mutation, durable cache, delivery coalescing, dropping/reordering events or wall-clock-only evidence.
  audit_decision: NO-GO. Agent-runtime does not own pending-input payloads, projection or delivery; it receives only `has_pending_turn_input` for post-turn scheduling. Real enqueue/drain/poll projection lives in thread-service and durable/model-visible recording lives in hooks, both outside this isolated scope.
  closest_candidate: Thread-service poll results own both singular `event` and vector `events`, requiring a payload clone under the current protocol. Removing it would change schema/consumer-visible ownership or require cross-owner lifetime redesign, all forbidden here.
  next_action: Close without implementation/review/tests. Any future `event` plus `events` optimization must be a separate protocol-compatibility task owned by thread-service, not agent-runtime.
  validation: Read-only crate/dependency/production/history inspection completed; no files changed.
  commit: none

- id: performance-183-plugin-metadata-assembly-hotspot-discovery
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_performance_discovery
  depends_on: canonical main `07f17e047`; independent of performance-179 through 182
  files: `codex-rs/plugin-service` normal plugin inventory/metadata projection only
  base_commit: 07f17e047
  status: no_go_complete
  objective: Identify at most one repeated deep clone, serialization or full plugin metadata projection within one normal inventory/load request, with a narrow plugin-service owner and measurable structural benefit; otherwise return NO-GO.
  constraints: Read-only discovery. Exclude tool schema assembly, connector resolution, filesystem watch/reload semantics, protocol/schema changes and cross-request caches.
  go_gate: GO requires a reachable production inventory/load chain, identical immutable plugin metadata work repeated in one request, exact ordering/error/lifetime evidence, a simplest sufficient existing-boundary fix and focused regression coverage.
  invariants: Plugin discovery order, enabled state, metadata/content identity, validation/errors, refresh behavior and consumer-visible results remain exact.
  forbidden_paths: No persistent cache/index, watcher redesign, protocol changes, broad plugin-service refactor, lazy behavior change or wall-clock-only evidence.
  audit_decision: NO-GO after pre-design review. The two local manifest reads jointly define existing error timing and freshness semantics; they are not safely interchangeable duplicate work.
  no_go_reason: Removing the resolution read delays missing/invalid manifest failure to detail and changes resolution-to-detail boundary mutation behavior. Retaining the resolution read cannot achieve 2-to-1, while reusing its snapshot sacrifices detail-time freshness. No narrow implementation preserves all three properties.
  invariants: First-match discovery order, plugin identity/source/policy/products/category, enabled/installed state, final rich metadata/assets/prompts, missing/invalid manifest error, product restriction, skills/hooks/apps/MCP order, Git InstallRequired/cached behavior and per-request freshness remain exact.
  blocker_resolution: Discovery ran on owner_main. Implementation is queued behind performance-182 on owner_dev because independent review is mandatory and owner_main's fixed reviewer path is unavailable.
  next_action: Close without implementation. Any future optimization requires an explicit behavior contract change for manifest error phase or freshness.
  validation: Read-only production/caller/filesystem inspection completed; fixed reviewer rejected the original design due to incompatible error-timing/freshness requirements; owner made no code changes and ran no validation.
  commit: none

- id: performance-182-command-output-projection-hotspot-discovery
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_performance_implementation
  depends_on: canonical main `0bcd921cf`; performance-181 merged
  files: `codex-rs/command-service` normal command output/event assembly and bounded projection only
  base_commit: 0bcd921cf
  status: installed_effective
  objective: Identify at most one repeated deep clone, serialization or full command-output projection within a single normal command lifecycle update, with a narrow command-service owner and measurable structural benefit; otherwise return NO-GO.
  constraints: Read-only discovery. Exclude app-server thread read, model/tool schema construction, PTY process semantics, protocol/schema changes and output truncation policy redesign.
  go_gate: GO requires a reachable production output chain, identical immutable output work repeated within one update, exact ordering/truncation/lifetime evidence, a simplest sufficient existing-boundary fix and focused regression coverage.
  invariants: stdout/stderr ordering, chunk boundaries, truncation, exit status, live event/history visibility, cancellation and terminal semantics remain exact.
  forbidden_paths: No PTY/process state redesign, protocol changes, durable cache, output-dropping policy change, background buffering or wall-clock-only evidence.
  audit_decision: GO. Background unified-exec exit assembly constructs one owned `ExecToolCallOutput`, clones the full struct into the event helper, then the helper clones all three strings again even though the caller only needs the Copy exit code afterward.
  before_after_ownership: Before, event assembly copies stdout/stderr/aggregated twice and then moves one aggregated copy. After, the caller saves exit_code and moves the output into the helper; the helper moves stdout/stderr and clones aggregated only once for the schema-required aggregated/formatted duplicate. Common success retained-output copy falls from roughly 4R to R.
  implementation_shape: Change only `unified_exec/async_watcher.rs`: save exit code before move, pass output by value without clone, destructure and move fields in the private event helper. Preserve the separately bounded model notification projection.
  invariants: Sequenced chunks, output-drained ordering, head/tail truncation, UTF-8 handling, stdout/stderr/aggregated/formatted bytes, exit/duration/status/metadata, observed-event plus notification pairing and notify_on semantics remain exact.
  blocker_resolution: Discovery ran on owner_main. Owner_dev implemented on canonical base `0bcd921cf` and reused fixed reviewer `/self/owner_dev/reviewer`.
  predesign_review: Conditional PASS. Only after all chunk/drain/truncation/UTF-8 and independent bounded-notification reads are complete may the caller save Copy exit_code and move output into the owned helper. The helper destructures and moves stdout/stderr; aggregated keeps exactly one required clone for the schema's aggregated/formatted duplicate. No borrow may cross await and event/notification order remains exact.
  next_action: Complete; installed in Runtime Capsule `sha256:d428da919701932dce466d64dadc82351d40a44d731b20db12000ecd6f268c34`.
  validation: Implementation review PASS. `rustfmt --edition 2024` on watcher and direct tests (stable-only imports_granularity warning); 1 MiB ownership pointer guard PASS; full `cargo test -p command-service` 33/33; `cargo check -p command-service` PASS; `git diff --check` PASS. Cargo.lock restored clean.
  commit: dev `784c149b3bffba8d90b050ddc1f685fc9c1725c5`; canonical merge `4a243f734717870f5786af9c5eeca3eab495478a`; installed_effective

- id: performance-181-tool-schema-assembly-hotspot-discovery
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_performance_implementation
  depends_on: canonical main `b1a5ec9f8`; performance-180 merged
  files: `codex-rs/tool-service` normal built-in/dynamic tool schema assembly and projection only
  base_commit: b1a5ec9f8
  status: installed_effective
  objective: Identify at most one repeated deep clone, serialization or full tool-schema projection within a single normal tool assembly, with a narrow tool-service owner and measurable structural benefit; otherwise return NO-GO.
  constraints: Read-only discovery. Exclude connector/app-mention resolution, model-service request building, protocol/schema shape changes, MCP refresh and cross-turn caches.
  go_gate: GO requires a reachable production assembly chain, identical immutable schema payload work repeated within one build, exact ordering/collision/ownership evidence, a simplest sufficient existing-boundary fix and focused regression coverage.
  invariants: Tool names/descriptions/input schemas/order, collision policy, enabled/disabled filtering, dynamic-tool precedence and provider-visible definitions remain exact.
  forbidden_paths: No schema redesign, persistent cache, connector inventory reuse, protocol changes, broad tool registry refactor or moving serialization work downstream.
  audit_decision: GO. During one tool build, discovery converts every immutable dynamic tool into a complete owned provider schema/search entry only to derive a fixed source description, then function domain converts the same tools again for the actual model-visible specs.
  before_after_ownership: Before, valid dynamic schemas/name/description are parsed and deeply projected twice; the discovery copy is discarded. After, function domain builds owned specs once and reports whether any conversion succeeded; discovery consumes only that fact while function specs are moved into their original domain position. Dynamic schema projection falls from two to one.
  implementation_shape: Add an internal function-domain build result containing existing specs plus `has_valid_dynamic_specs`; let assembly temporarily hold it, append discovery in the original domain position using the validity fact, then move function specs at the original function position. Keep runtime `search_infos_from_parts` unchanged.
  invariants: Validity uses the exact current projector, all-invalid behavior, source wording/order, provider-visible tool order/schema, namespace collision/sort, builtin/dynamic precedence, defer_loading, code mode and runtime search output remain exact.
  blocker_resolution: Discovery ran on owner_main. Owner_dev implemented on canonical base `b1a5ec9f8` and reused fixed reviewer `/self/owner_dev/reviewer`.
  predesign_review: Conditional PASS. The early phase must be pure owned dynamic definition projection only: no append, name reservation, collision/sort/precedence mutation or other assembly side effects. All commit side effects remain at the original function-domain position. Validity must be the current projector success fact, not post-collision/code-mode final non-emptiness. Discovery consumes only the boolean at its original position; runtime `search_infos_from_parts` remains unchanged.
  next_action: Complete; installed in Runtime Capsule `sha256:d428da919701932dce466d64dadc82351d40a44d731b20db12000ecd6f268c34`.
  validation: Final exact-diff review PASS. `rustfmt --edition 2024` on the three changed domain files (stable-only imports_granularity warning); focused dynamic projection tests 2/2; focused discovery source test 1/1; full `cargo test -p codex-tool-service` 116/116; `cargo check -p codex-tool-service` PASS; affected `cargo check -p thread-service` PASS; `git diff --check` PASS. Cargo.lock restored clean.
  commit: dev `4c4001e5369c8295043d249da9998d8e58abdf9f`; canonical merge `00e222b61628b5a6bacc22b6a56bc792f3a9799c`; installed_effective

- id: performance-180-model-request-payload-hotspot-discovery
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_performance_implementation
  depends_on: canonical main `f292b92a6`; independent of performance-179
  files: `codex-rs/model-service/src` normal sampling request preparation/transport retry path excluding model catalog/cache/provider discovery
  base_commit: f292b92a6
  status: installed_effective
  objective: Identify at most one repeated deep clone, serialization or request-body projection of the same immutable model input within one normal sampling attempt or transport retry, with a narrow model-service owner and measurable structural benefit; otherwise return NO-GO.
  constraints: Read-only discovery. Exclude thread-service history creation, app-server thread read, model catalog/cache, protocol/schema/provider capability changes and cross-request caches.
  go_gate: GO requires a reachable production request chain, identical payload work repeated without mutation, exact retry/idempotency/lifetime ownership evidence, a simplest sufficient existing-boundary fix and focused regression coverage.
  invariants: Provider-visible request bytes/order, tool/schema content, retry/backoff/idempotency, streaming behavior, telemetry/redaction and provider-specific compatibility remain exact.
  forbidden_paths: No protocol/provider redesign, durable cache, request reuse across mutated histories, hidden telemetry changes, moving serialization to another layer or wall-clock-only evidence.
  audit_decision: GO. When freeform apply_patch is present, `Prompt::get_formatted_responses_input` first deep-clones immutable prompt items into an owned prepared request, then deep-clones every prepared item into a temporary Vec solely to rewrite matching shell outputs before moving them back over the originals.
  before_after_ownership: Before, each HTTP/WS attempt performs the necessary prompt-to-prepared payload clone plus a second full payload clone and temporary Vec. After, the prepared request remains the sole owned copy and the same sequential rewrite runs directly over mutable item references, reducing full payload clones from two to one while retaining per-attempt rebuild semantics.
  implementation_shape: In private model-service prompt code, let the shell-output reserializer accept a one-pass mutable ResponseItem iterator or the tuple-item projection, then pass `prepared.iter_mut().map(|(item, _)| item)`. Preserve source sidecar alignment and the existing call-before-output/first-output-only state machine.
  invariants: Item/source order and cardinality, freeform gating, call type recognition, malformed output passthrough, duplicate-output behavior, structured text bytes, HTTP/WS payload identity, telemetry and retry/idempotency remain exact.
  blocker_resolution: Discovery ran on owner_main. Owner_dev fast-forwarded to `f292b92a6`, reused fixed reviewer `/self/owner_dev/reviewer`, and retained request rebuilding on every attempt.
  next_action: Complete; installed in Runtime Capsule `sha256:d428da919701932dce466d64dadc82351d40a44d731b20db12000ecd6f268c34`.
  validation: Initial and final exact-diff static reviews PASS. `rustfmt --edition 2024` on both changed Rust files (stable-only imports_granularity warning); focused reserializer tests 6/6; formatted gate/source tests 2/2; `cargo test -p model-service --test clients` 9/9; `cargo test -p model-service --test responses_websocket_stale_retry` 16/16; `cargo check -p model-service` PASS; `git diff --check` PASS. Cargo.lock restored clean.
  commit: dev `5f30d959339d3c6d5fa4f09b2a335e6e3f90d17e`; canonical merge `c1990a8cf0f2be350aaaf8e0d5907f0101b76039`; installed_effective

- id: performance-179-live-thread-read-projection-discovery
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_performance_optimization
  depends_on: canonical main `4c9a37542`; independent of performance-178
  files: app-server loaded/running `thread/read` projected-thread boundary and focused tests only
  base_commit: 4c9a37542
  status: installed_effective
  objective: Remove the second full rollout-to-display-turn projection from one loaded thread/read while preserving active-command and response semantics.
  audit_decision: GO. A loaded thread/read obtains one necessary owned `LiveThreadDisplaySnapshot`, then app-server replays the same immutable rollout items twice: once to populate all display turns and again to rebuild all turns solely to retain in-progress command items.
  before_after_ownership: Before, each loaded read deep-clones Limited rollout payloads and constructs complete display turns twice. After, the first projection remains authoritative; active commands are derived by a borrowed scan of its surviving turns plus the already extracted synthetic active-command items, cloning only the small response set. Full replay and rollout payload clone counts fall from two to one.
  implementation: Replaced the rollout-based helper with `apply_active_command_items_from_projected_thread(&mut Thread)`, which scans surviving turns then the reducer-extracted active-command sidecar, filters in-progress commands, dedupes first-seen ids, assigns `Some(vec)` and invokes unchanged exit reconciliation. The loaded caller clears the preexisting live sidecar immediately before the authoritative reducer so only extracted synthetic activity participates. The helper cannot accept rollout items, structurally preventing a second replay.
  invariants: Single-snapshot consistency, turn/item order/content, compaction pruning, includeTurns response behavior, active command ordering/dedupe, cross-turn exit completion, lifecycle/status overlays, loaded-vs-cold authority and protocol identity remain exact.
  independent_review: Fixed `/self/owner_dev/reviewer` pre-implementation Pass. Final review found one P2: a manual turns-clear test did not cover production includeTurns ordering. It was replaced with same-snapshot true/false calls through `project_thread_from_runtime_snapshots`; re-review and final Pass reported no remaining findings.
  validation: Targeted rustfmt and `git diff --check` passed. Focused activity-projection module tests passed 32/32, and the production includeTurns parity test passed. An initial compile failed only because the new test omitted the existing `PathBufExt` trait import; adding that test-only import resolved it. `cargo check --manifest-path codex-rs/Cargo.toml -p app-server` and non-release `cargo build --manifest-path codex-rs/Cargo.toml -p app-server --bin app-server` passed. Cargo.lock remained unchanged.
  next_action: Complete; canonical merge `df3754c87b` is installed in Runtime Capsule `sha256:d428da919701932dce466d64dadc82351d40a44d731b20db12000ecd6f268c34`.
  commit: dev `e382632890d61fa4ea3a49287dc835568fa1c874`; canonical merge `df3754c87b`; installed_effective

- id: performance-178-context-projection-hotspot-discovery
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_performance_optimization
  depends_on: dev baseline `75eb3be03`; independent of performance-176 and performance-177
  files: `codex-rs/context-manager/src/history.rs`, focused `history_tests.rs`
  base_commit: 75eb3be03
  status: installed_effective
  objective: Remove the second full retained-history payload clone from normal `ContextManager::for_prompt` while preserving projection and normalization semantics exactly.
  audit_decision: GO. Normal prompt preparation first deep-clones the complete ContextManager snapshot to release live state ownership, then `for_prompt(self)` borrows that already-owned snapshot and deep-clones every retained item again before discarding the original. The first snapshot clone is necessary; the second payload clone is not.
  before_after_ownership: Before, each normal request and retry performs two deep history payload clones. After, `for_prompt` collects the same quarantine targets, filters its owned `self.items` in place and moves retained items through the existing normalization path, reducing deep clones from two to one while preserving the required detached snapshot.
  implementation: `for_prompt` now clones the same owned quarantine targets and applies the identical exclusion predicate with `Vec::retain`, then executes the unchanged normalization sequence. `projected_model_context_items` remains intact for token/accounting callers. No API, cache, index, schema or authority boundary changed.
  invariants: Exact quarantine call/output exclusion and marker retention, item order, projection-before-normalization ordering, missing-output/orphan/image normalization, token accounting and provider-visible request identity remain unchanged.
  independent_review: Fixed `/self/owner_dev/reviewer` pre-implementation design review and final exact-diff review both Pass with no findings. Reviewer confirmed predicate equivalence, retain order/allocation ownership, projection-before-normalization and focused test validity.
  validation: Targeted rustfmt and `git diff --check` passed. Full `cargo test --manifest-path codex-rs/Cargo.toml -p codex-context-manager` passed, covering existing image, normalization, quarantine, rollback and token/accounting suites plus new 1 MiB pointer-identity target/no-target tests. `cargo check --manifest-path codex-rs/Cargo.toml -p codex-context-manager` passed. Cargo.lock remained unchanged; no thread-service or app-server validation was needed because scope did not expand.
  next_action: Complete; canonical merge `8f851491db` is installed in Runtime Capsule `sha256:d428da919701932dce466d64dadc82351d40a44d731b20db12000ecd6f268c34`.
  commit: dev `fbdabc71be4d85ae1635f30c4aab76ce3b674f6b`; canonical merge `8f851491db`; installed_effective

- id: performance-177-thread-turn-projection-hotspot-discovery
  owner: /self/owner_dev
  reviewer: fixed `/self/owner_dev/reviewer`
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_performance_optimization
  depends_on: canonical `1f1ed7960`; independent of blocked performance-176
  files: `codex-rs/thread-service/src/session/turn.rs`, focused `session/tests/turn_flow.rs`
  base_commit: 1f1ed7960
  status: installed_effective
  objective: Remove one repeated O(payload) user-input clone/projection from the positive-context-window normal-turn path without changing model input, tools, history or recovery behavior.
  before_after_ownership: Before, deterministic non-empty input was cloned/projected once for context-window JSON/token estimation and discarded, then cloned/projected again for initial tool assembly before that second item moved into history. After, one turn-local owned `ResponseItem` is borrowed for the identical estimate, borrowed by `built_tools`, then moved into history; structural clone/projection count is 2 -> 1, while required JSON serialization remains 1 -> 1.
  implementation: Added a positive-window and existing deterministic-eligibility-gated local projection, a borrowed estimator preserving exact `serde_json::to_string` plus `approx_token_count` conversion, and a `take()` fallback at initial tool construction. None/zero/negative windows, `LocalImage`, mixed `LocalImage` and unknown variants retain the old projection timing and fallback.
  invariants: Model-visible bytes/order, attachment identity, token classification, tool/hooks/history/provider behavior, pending input, compact/recovery, retry/cancel and app-mention semantics remain unchanged. No public API, schema, session cache or durable/shared state was added.
  independent_review: Fixed reviewer completed pre-implementation design review and final exact-diff review; both Pass with no findings. Reviewer confirmed gating, JSON/token equivalence, owned lifetime/moves, LocalImage late-read behavior and focused coverage.
  validation: Targeted rustfmt and `git diff --check` passed. Full focused `thread-service` `session::tests::turn_flow` test group passed. `cargo check --manifest-path codex-rs/Cargo.toml -p thread-service` passed. Non-release `cargo build --manifest-path codex-rs/Cargo.toml -p app-server --bin app-server` passed. Cargo.lock remained unchanged.
  next_action: Complete; canonical merge `51bc420aa8` is installed in Runtime Capsule `sha256:d428da919701932dce466d64dadc82351d40a44d731b20db12000ecd6f268c34`.
  commit: dev `307cc9237d96d98aaed80065566d022295f1bb64`; canonical merge `51bc420aa8`; installed_effective

- id: performance-176-app-mention-lexical-scan-reuse
  owner: /self/owner_main
  reviewer: /self/owner_main/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: main
  task_type: bounded_performance_discovery_and_implementation
  depends_on: performance-174 proved byte-identical text can be rescanned across repeated built-tools calls while connector resolution must remain fresh; performance-175 removed common-case text copying
  files: `skill-service-api::app_mentions` lexical scan/resolve boundary and thread-service normal-turn/built-tools callers only
  base_commit: 05d5a14a2e
  status: blocked_fixed_reviewer_runtime_lifecycle
  objective: Determine whether one turn-local lexical mention scan can be reused across repeated built-tools calls while every call still resolves against freshly refreshed connector selection and availability; implement only if the split has a narrow existing owner and measurable eliminated work.
  design_intent: Separate immutable text parsing from refresh-sensitive connector resolution only if this makes the already-proven repeated scan removable without caching dynamic connector results or adding durable state.
  problem_model: Setup and sampling-loop built-tools calls may receive identical retained user text but intentionally refresh MCP tools and connector availability before mention resolution. The current combined scan+resolve API forces lexical rescanning to preserve that freshness.
  invariants: Exact message boundaries, plain/linked mention grammar, first-seen ordering, conflicts, selected-plugin behavior, available-connector filtering, fresh connector inventory on every build, compact/recovery behavior and provider-visible tool exposure remain unchanged.
  forbidden_paths: No caching resolved connector ids/tools, hashing or copying full text as cache keys, cross-turn/durable cache, connector inventory reuse, parser grammar change, public protocol/schema/state additions or speculative general framework.
  implementation_shape: Prefer one private typed lexical result owned for the current turn and passed into the existing fresh resolver. If lifetimes, mutation boundaries or multiple text projections prevent a simple sufficient split, return NO-GO rather than adding a cache/state machine.
  minimum_regression: zero/one/multiple messages; plain and linked mentions including cross-fragment joined text; duplicates/conflicts; connector enable/disable or selection change between repeated resolves; tool-only follow-up with unchanged text; large repeated input proving lexical work occurs once while resolution occurs per build.
  audit_decision: Narrow GO. Reuse the existing `CollectedToolMentions` as a turn-local lexical fact only across tool/assistant follow-ups. Every `built_tools` call still refreshes MCP inventory, connector selection and plugin-aware availability before fresh resolution. Invalidate on accepted pending user input, stop-hook user prompt and successful compact/recovery compact. Setup-to-initial reuse is permitted only when the projections are structurally identical; BrowserAnnotation, LocalImage and multiple non-empty text fragments conservatively rescan.
  blocker: The mandatory fixed reviewer `/self/owner_main/reviewer` is persisted as final/completed but cannot be resumed or closed. Owner and PM both reproduced runtime rejection: `followup_task`, `close_agent` and same-name rebuild return `agent path ... already exists`. No alternate reviewer was created and implementation did not start.
  next_action: Restore resumability or reusable replacement semantics for the exact fixed reviewer path, then perform design review before implementation. After Pass, owner implements, runs focused tests plus affected crate checks and non-release app-server build, and commits canonical main.
  validation: Read-only discovery completed; no product files changed. Implementation and review remain blocked.
  commit: pending

- id: performance-175-built-tools-user-message-borrow-audit
  owner: /self/owner_main
  reviewer: pending only if an optimization is approved
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: main
  task_type: bounded_read_only_allocation_audit
  depends_on: performance-174 confirmed each built-tools pass allocates a full `Vec<String>` user-message projection before scanning
  files: thread-service `built_tools` user-message collection and connector filter/scanner input signatures only
  base_commit: c0b165cb1
  status: canonical_committed_pending_capsule_delivery
  objective: Determine whether built-tools can borrow user-message text as `&str` instead of cloning every message into `String`, while retaining fresh mention resolution on every call.
  constraints: Read-only. Exclude scan-result caching, parser/resolver splitting, connector state reuse, history mutation and public API changes beyond private/internal borrowed inputs.
  go_gate: GO requires all message sources to outlive the scan/filter operation, no downstream ownership need, measurable allocation removal and focused large/repeated-input equivalence tests. Otherwise return NO-GO.
  audit_decision: GO with a minimal `Cow<'a, str>` representation. A pure `Vec<&str>` is not equivalent because one user message can contain multiple retained `InputText` fragments that are currently concatenated without separators, and mentions may span fragment boundaries. Lifetimes are otherwise safe: all awaits precede collection and downstream scanning is synchronous/read-only.
  before_after_ownership: Before, every retained user message allocates and copies its full text through `join("")`, including the common single-fragment case. After, a single retained fragment is borrowed; only multi-fragment messages allocate the same joined string. Downstream still receives the identical per-message text and performs fresh connector resolution on every call.
  implementation_shape: Use `std::borrow::Cow<'a, str>` only at the private/internal collector/wrapper boundary, then create borrowed `&str` views for the existing scanner/filter. Do not change parsing/resolution or retain text past the synchronous operation.
  invariants: Exact no-separator multi-fragment concatenation, message boundaries, contextual/summary/warning/image-marker filtering, BrowserAnnotation generated text, mention conflicts and connector exposure remain unchanged.
  forbidden_path: No cache, streaming parser, fragment-wise scan, cross-turn state, connector reuse or broad public generic abstraction.
  implementation: `collect_compaction_user_messages` now returns `Vec<Cow<'a, str>>`: one retained fragment borrows the original text, multiple fragments preserve exact `join("")` ownership, and empty messages remain excluded. Built-tools creates only an ephemeral `Vec<&str>` pointer view for the synchronous borrowed connector filter.
  independent_review: Fixed reviewer found one blocking ambiguous `Cow::Owned` test inference; explicit `Cow::<str>::Owned` fixed it. Re-review and final post-rustfmt diff review Pass with no remaining findings.
  next_action: Include `f831ce9bfb4d1abaf29462e690d388a15095cbb6` in the next complete Runtime Capsule.
  validation: Owner passed collector/app-mention/turn-flow tests, three-crate checks and non-release app-server build. PM independently inspected the five-file diff and reran collector 7/7 plus app-mention 13/13. The 1 MiB test proves borrowed pointer/length identity; multi-fragment plain and linked mentions prove exact owned concatenation. Cargo.lock is clean.
  commit: f831ce9bfb4d1abaf29462e690d388a15095cbb6

- id: performance-174-app-mention-repeat-scan-audit
  owner: /self/owner_main
  reviewer: pending only if an optimization is approved
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: main
  task_type: bounded_read_only_normal_turn_performance_audit
  depends_on: code-health-144 changed app-mention scanner inputs to borrowed text without changing parsing ownership
  files: thread-service normal-turn app mention detection/resolution and `skill-service-api::app_mentions` scanner callers only
  base_commit: 068136e19
  status: no_go_complete
  objective: Determine whether the same immutable user text is fully scanned more than once for app mentions during one normal turn and whether one result can be reused without changing conflict, ordering or validation semantics.
  constraints: Read-only. Exclude skill mention counts, connector/tool rebuilds, compact/recovery, LocalImage projection and public APIs.
  go_gate: GO requires exact same-input/same-config repeated scans on the reachable normal-turn path, eliminated work rather than relocated work, and focused equivalence evidence. Otherwise return NO-GO.
  audit_decision: NO-GO. Repeated scans are reachable: setup, initial built-tools and each normal sampling loop can scan byte-identical text on tool-only follow-ups. However every built-tools call intentionally refreshes MCP tools, connector selection and plugin-aware available connectors before resolving mentions.
  alternatives_rejected: Reusing final connector ids would freeze refresh-sensitive enablement/conflict semantics. Reusing lexical mentions requires splitting the current scan+resolve API or a keyed text cache with extra ownership/hash work, neither of which is a simple result move/borrow under this tranche.
  next_action: Closed. A future candidate may separately split lexical scanning from resolution with explicit refresh tests; do not cache resolved connector state across builds.
  validation: Read-only phase/input/config/cost audit completed; no files or tests changed.
  commit: none

- id: code-health-173-preload-subscription-surface-reachability
  owner: /self/owner_main
  reviewer: pending only if a deletion is approved
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: main
  task_type: bounded_read_only_event_bridge_audit
  depends_on: code-health-164 audited invoke surfaces but explicitly excluded event subscriptions
  files: Root Worker main event senders, preload `codexDesktop` subscription helpers, ambient declarations and production renderer consumers only
  base_commit: 3813aff8d
  status: no_go_complete
  objective: Find at most one event subscription surface with no production sender or no production consumer whose complete sender/bridge/type path can be removed.
  constraints: Read-only. Exclude browser-page/terminal preloads, app-server server-request dispatch, dynamic event channels and any subscription with restart/recovery or approval semantics.
  go_gate: GO requires exact sender→bridge→consumer/type evidence and preserved unsubscribe behavior for remaining surfaces. Otherwise return NO-GO.
  audit_decision: NO-GO. All four main-window subscription methods have production senders/triggers, renderer consumers, cleanup and ambient types: generic app-server request/notification/status, browser state, browser annotation and terminal state. Sender-only, consumer-only and test-only difference sets are empty.
  exclusions_confirmed: The generic app-server subscription is a supported raw event entry and cannot be removed by subtype search. Browser-page/terminal internals and dynamic approval/restart channels remain outside this audit.
  next_action: Closed. Do not repeat without a concrete sender or consumer removal.
  validation: Read-only sender→bridge→consumer→cleanup/type audit completed; no files or tests changed.
  commit: none

- id: performance-172-bootstrap-thread-normalization-audit
  owner: /self/owner_main
  reviewer: pending only if an optimization is approved
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: main
  task_type: bounded_read_only_cross_process_projection_audit
  depends_on: code-health-160 and 169 established the global metadata-only bootstrap listing owner
  files: Root Worker main bootstrap thread normalization, IPC payload and renderer bootstrap/sidebar ingestion only
  base_commit: 96a1255f6
  status: no_go_complete
  objective: Determine whether every bootstrap thread row is normalized twice with equivalent work across main and renderer, and whether one projection can be eliminated without weakening the IPC contract.
  constraints: Read-only. Exclude selected-thread hydration, thread/list server behavior, sidebar redesign, schema changes and caching.
  go_gate: GO requires field-by-field equivalence, proven O(N) duplicate work on the bootstrap path and a single authoritative normalization owner with safe focused tests. Otherwise return NO-GO.
  audit_decision: NO-GO. Main normalization owns protocol/runtime coercion and feeds restart fanout; renderer normalization owns cross-process unknown-input validation plus legacy/display reconciliation used by several entry paths. They are not field-equivalent projections.
  performance_evidence: Bootstrap performs N normalizer calls on each side, but canonical metadata-only empty-turn rows normally take the renderer identity fast path. Removing the map would trust an ambient `unknown[]` IPC payload without a brand/validator; removing main normalization would lose runtime overlay/coercion before recovery.
  next_action: Closed. A future optimization requires an explicit validated/typed bootstrap payload contract and integration seam; do not delete either normalizer under the current boundary.
  validation: Read-only stage/field/history/test audit completed; no files or tests changed.
  commit: none

- id: performance-171-tui-loaded-subagent-backfill-read-audit
  owner: /self/owner_main
  reviewer: pending only if an optimization is approved
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: main
  task_type: bounded_read_only_caller_substitution_audit
  depends_on: code-health-162 proved `thread/read(includeTurns=false)` remains O(history) and identified TUI loaded-subagent backfill as a looped caller
  files: TUI session lifecycle loaded-subagent backfill/liveness callers and existing lightweight thread loaded/list/status metadata APIs only
  base_commit: 03d4a2b9b
  status: no_go_complete
  objective: Determine whether the TUI can replace repeated heavy `thread/read(includeTurns=false)` calls with existing loaded/status/list metadata without changing agent identity, lifecycle or display behavior.
  constraints: Read-only. Exclude server API/schema changes, thread-read semantics, initial session hydration and renderer clients.
  go_gate: GO requires a precise field-by-field equivalence for the caller's actual needs and a bounded caller-only change with focused tests; otherwise return NO-GO.
  audit_decision: NO-GO. Backfill needs id plus spawn parent, nickname and role for every loaded thread; liveness additionally depends on lifecycle and per-thread terminal-versus-transient error semantics. `thread/loaded/list` exposes only ids, while metadata-only `thread/list` omits loaded ephemeral forks and its lifecycle is not the authoritative loaded-state source.
  alternatives_rejected: Joining loaded ids with persisted list rows would lose pre-connect ephemeral parent/role facts; defaulting missing fields violates the contract, and per-thread fallback retains the looped heavy reads. Notifications are future-only and local agent navigation can be stale/incomplete.
  next_action: Closed. A future optimization requires a new provider-neutral loaded metadata/status snapshot API and is not a caller-only tranche.
  validation: Read-only caller/field/API/error/retry audit completed; no files or tests changed.
  commit: none

- id: code-health-170-main-helper-dead-parameter-audit
  owner: /self/owner_main
  reviewer: pending only if a cleanup is approved
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: main
  task_type: bounded_read_only_internal_api_audit
  depends_on: code-health-169 removed one proven legacy parameter from a named main helper
  files: named internal helper declarations and static callers in Root Worker `electron/main.cjs` only
  base_commit: 4c90cfe9c
  status: no_go_complete
  objective: Find at most one additional completely unread formal parameter on a named internal helper whose removal narrows a stale contract without changing behavior.
  constraints: Read-only. Exclude IPC/EventEmitter/Electron callbacks, interface/adapter methods, destructured compatibility inputs, platform-specific branches, public exports and test fakes.
  go_gate: GO requires exact body/reference/caller/reflection evidence and a focused seam; otherwise return NO-GO.
  audit_decision: NO-GO. AST plus lexical-scope analysis found 165 named local functions and 240 parameter bindings. The only ten zero-reference bindings occur in six Electron WebContents/EventEmitter listeners; each is a positional callback slot with later parameters still read, so removal would shift framework arguments.
  exclusions_confirmed: Top-level named helpers have no zero-reference simple formals. No non-callback migration residue, arity/reflection or dynamic-call candidate remains.
  next_action: Closed. Do not treat underscore-prefixed Electron listener slots as dead internal API.
  validation: Read-only AST/scope and registration/removal identity audit completed; no files or tests changed.
  commit: none

- id: code-health-169-internal-thread-list-parameter-audit
  owner: /self/owner_main
  reviewer: pending only if a cleanup is approved
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: main
  task_type: bounded_read_only_internal_api_audit
  depends_on: code-health-163 retained the internal metadata-only list helper after deleting its renderer bridge
  files: Root Worker main internal `listThreads` wrapper, its bootstrap/recovery callers and `threadList.cjs` API only
  base_commit: 6ca0fa293
  status: canonical_committed_pending_capsule_delivery
  objective: Determine whether the internal `cwd` parameter is semantically dead and can be removed from the wrapper/callers to make metadata-only global listing ownership explicit.
  constraints: Read-only. Exclude changing project filtering, thread/list protocol params, bootstrap/recovery behavior or the reusable `threadList.cjs` API unless proven necessary.
  go_gate: GO requires all call sites, wrapper body and tests to prove the argument is ignored and no dynamic caller depends on arity/forwarding. Otherwise return NO-GO.
  audit_decision: GO. `main.cjs::listThreads(cwd)` never reads `cwd` or `arguments` and does not forward it. Its two dependency-injection sites wrap `listThreads(defaultWorkspace)`, while every consumer and test fake invokes the dependency with zero arguments. No arity/reflection/dynamic consumer exists.
  history_evidence: The initial implementation forwarded cwd to `thread/list`; `ab036ef439` removed that filtering for global listing but left the parameter. Later global pagination and `useStateDbOnly: true` migrations made the ownership explicit.
  before_after_ownership: Before, a global metadata-only wrapper advertises a misleading local-workspace argument through two closures. After, the wrapper is zero-argument and both DI sites pass the function directly; `threadList.cjs`, protocol params, `/self` materialization and global listing behavior remain unchanged.
  forbidden_path: Do not change the reusable `threadList.cjs` signature, add project filtering, change DI consumer APIs or touch renderer/protocol code.
  implementation: Changed the main wrapper to zero arguments and replaced both default-workspace closures with direct `listThreads` references. The wrapper body, reusable paginator and `/self` materialization are unchanged.
  independent_review: Fixed reviewer Pass with no P0/P1/P2; confirmed all callers, direct-reference `this`/arity/identity safety, hoisting, DI and global listing semantics.
  next_action: Include `12b32a114bf898fb9906d6db47e465e087b98a31` in the next complete Runtime Capsule with 163–166 and the existing pending low-risk batch.
  validation: Owner passed main syntax, thread-list 4/4, bootstrap recovery 12/12, runtime launch state 12/12 and Root Worker build (412 modules). PM independently inspected the single-file three-point diff and reran the three focused suites (28/28).
  commit: 12b32a114bf898fb9906d6db47e465e087b98a31

- id: code-health-168-preload-type-runtime-parity-audit
  owner: /self/owner_main
  reviewer: pending only if a repair is approved
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: main
  task_type: bounded_read_only_bridge_contract_audit
  depends_on: code-health-163 through 166 removed four proven dead renderer surfaces
  files: Root Worker preload `codexDesktop` exposure and `src/electron.d.ts` ambient interface only
  base_commit: abc331674
  status: no_go_complete
  objective: Find at most one exact runtime/type parity mismatch that leaves a stale ambient method or an untyped production preload method, with a narrow ownership repair.
  constraints: Read-only. Exclude semantic type-quality improvements, event payload redesign, browser/terminal internal preloads, generated artifacts and broad interface regeneration.
  go_gate: GO requires exact method-name evidence after accounting for spread groups, aliases, subscription helpers and platform-conditional exposure, plus a real production/test consequence. Otherwise return NO-GO.
  audit_decision: NO-GO. Executing the real preload in a temporary VM produced 80 `codexDesktop` own method keys; an independent TypeScript AST parse produced 80 ambient interface members with no duplicates. Both exact set differences are empty after expanding invoke groups, aliases, manual methods and subscription helpers.
  exclusions_confirmed: `openBrowserDevTools` is runtime-present but ambient-optional; the name matches and optionality is semantic type precision outside this tranche. Browser-page/terminal preloads and payload/return type quality remain excluded. The four surfaces removed by 163–166 are absent on both sides.
  next_action: Closed. Do not regenerate or churn the interface without a new exact mismatch.
  validation: Read-only VM/AST comparison completed; no tracked files, tests or untracked assets changed.
  commit: none

- id: code-health-167-package-startup-contract-test-diagnosis
  owner: /self/owner_main
  reviewer: pending only if a fix is approved
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: main
  task_type: bounded_read_only_baseline_test_diagnosis
  depends_on: code-health-166 validation exposed one package-mac-app source-regex failure that reproduces on its base
  files: `apps/root-worker-prototype/scripts/package-mac-app.test.cjs` startup contract assertion and the exact main startup block it inspects
  base_commit: 17193b241
  status: canonical_complete_test_only
  objective: Determine whether the failing assertion represents a real payload readiness ordering regression, a stale brittle source assertion or an unsupported packaging expectation, then identify the correct test owner.
  constraints: Read-only. No product/test edits, packaging execution, Runtime Capsule build or changes to startup/recovery ordering.
  diagnosis: Stale formatting-sensitive source assertion, not a product ordering regression. The original guard/test arrived together in `b8c07b048`; `05f015e329` later reformatted the unchanged `app.whenReady()` member chain across lines, after which the regex requiring adjacent `app.` failed.
  contract_evidence: Current startup still claims the managed payload before regular UI lifecycle, settles Computer Use overlay startup before app-server start, awaits Electron ready and AppServerClient Host lifecycle readiness, runs startup recovery, activates the payload window and only then resolves payload ready. Existing payload-launch/app-server tests cover the underlying owners.
  implementation_shape: Test-only one-pattern repair from `app\.whenReady()` to `app\s*\.whenReady()`. This permits only member-chain formatting whitespace while still requiring the call to be the first statement in the claim-ok block; do not use a broad cross-statement wildcard or move production code.
  implementation: Changed only the test regex from `app\.whenReady` to `app\s*\.whenReady`. The surrounding `{\s*app` still requires `app.whenReady()` to be the first non-whitespace statement in the claim-ok block; no production or packaging code changed.
  independent_review: Fixed reviewer Pass with no P0/P1/P2; confirmed the one-line test-only scope and preserved semantic constraint.
  next_action: Complete. Pure test repair requires no Runtime Capsule delivery.
  validation: Owner passed package 8/8, payload-launch 6/6, app-server client 61/61 and diff checks. PM independently inspected the one-line diff and reran package plus payload-launch tests (14/14). Existing untracked dist-seed-capsule was untouched.
  commit: f203a67cad382dbf0161f5a573b0946188fde0cc

- id: code-health-166-renderer-health-bridge-reachability
  owner: /self/owner_main
  reviewer: pending only if a deletion is approved
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: main
  task_type: bounded_read_only_diagnostic_bridge_audit
  depends_on: code-health-164 identified `health` as unused but excluded it pending readiness/diagnostic contract analysis
  files: Root Worker renderer/preload/main health IPC surface, readiness callers and documented automation/diagnostic entrypoints only
  base_commit: 4b4702a81
  status: canonical_committed_pending_capsule_delivery
  objective: Determine whether renderer-facing `health` is a dead bridge or a supported readiness/diagnostic contract that must remain.
  constraints: Read-only. Exclude changing app-server readiness, bootstrap, mobile health, Launcher probes, automation setup or internal status computation.
  go_gate: GO only if no production, test, documented automation or operational entry invokes the bridge and all readiness paths have independent owners. Any supported diagnostic use makes this NO-GO.
  audit_decision: GO. The bridge has had no production, test, documentation, operational, CDP/Playwright, menu, webview or extension consumer since introduction. It only repeats workspace/app-server facts already owned by startup and bootstrap.
  before_after_ownership: Before, an unused renderer method can await app-server readiness and repeat startup facts. After, Electron startup owns payload readiness, bootstrap owns renderer metadata/readiness payload, AppServerClient owns request readiness, renderer recovery owns healthy deadlines and Launcher/Capsule owns activation supervision.
  deletion_scope: Remove the preload token, main `codex:health` handler and ambient declaration; extend the VM registry test with method and literal-channel absence.
  invariants: `ensureDefaultWorkspace`, AppServerClient initialization/ready, bootstrap, mobile connection info, payload startup readiness, renderer healthy reporting and Launcher supervision remain unchanged.
  forbidden_path: Do not change readiness ordering, bootstrap response, workspace setup, app-server status, mobile, Launcher, packaging or automation setup.
  implementation: Removed the preload `health` token, main `codex:health` handler and ambient declaration. Extended the VM registry test to prove the renderer method and literal channel are absent while bootstrap exact invocation remains covered.
  independent_review: Fixed reviewer Pass with no P0/P1/P2; confirmed the complete surface deletion, robust literal assertion, preserved readiness owners and no unrelated bridge churn.
  next_action: Include `544ce11ff795d37c9aca86acd0896e4e02f960e1` in the next complete Runtime Capsule with 163–165 and the existing pending low-risk batch.
  validation: Owner passed preload 6/6, app-server client 61/61, workspace 11/11 and Root Worker build (412 modules). Package startup tests were 7/8; the single source-regex failure reproduces on base because unrelated startup logic now sits between the expected statements. PM independently inspected the four-file diff and reran preload plus app-server client tests (67/67).
  commit: 544ce11ff795d37c9aca86acd0896e4e02f960e1

- id: code-health-165-renderer-relaunch-bridge-reachability
  owner: /self/owner_main
  reviewer: pending only if a deletion is approved
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: main
  task_type: bounded_read_only_privileged_bridge_audit
  depends_on: code-health-164 identified `relaunchApp` as unused but excluded it pending recovery-ownership analysis
  files: Root Worker renderer/preload/main relaunch IPC surface and internal restart-recovery owner only
  base_commit: 1a9723473
  status: canonical_committed_pending_capsule_delivery
  objective: Determine whether renderer-facing `relaunchApp` is an unused privileged bridge separable from the main-owned runtime/client restart recovery path, with a complete deletion boundary.
  constraints: Read-only. Exclude changing restart/recovery semantics, Runtime Capsule activation, app-server notifications, crash recovery UI and the internal relaunch owner.
  go_gate: GO requires proof that no production renderer or supported external entry invokes the bridge and that every real relaunch path calls the main-owned owner directly. Otherwise return NO-GO.
  audit_decision: GO. The renderer bridge has no production, test, documentation, menu, webview, extension or automation consumer. Its handler performs no validation/audit/bookkeeping and only forwards a renderer-controlled reason to the main-owned relaunch adapter.
  before_after_ownership: Before, an unused renderer method can trigger full application relaunch while production restart/recovery paths are independently main-owned. After, only the main-owned Runtime Capsule notification/controller, crash recovery and internal relaunch adapters retain restart authority.
  deletion_scope: Remove the preload token, `codex:relaunchApp` handler and ambient method declaration; extend the existing VM registry test with method and literal-channel absence.
  invariants: App-server restart notifications, durable intent/handoff, expected restart bookkeeping, Launcher selection/commit/rollback, app-server stop/exit, renderer crash/safe-mode recovery and internal relaunch owners remain byte-for-byte unchanged.
  forbidden_path: Do not modify `requestClientRelaunch`, `appRelaunch`, runtime restart controller, crash recovery, Launcher, `request_runtime_restart`, health or platform-specific behavior.
  implementation: Removed the preload `relaunchApp` token, main `codex:relaunchApp` handler and ambient method declaration. Extended the VM registry test to prove the renderer method and literal channel are absent; all internal relaunch/recovery owners remain unchanged.
  independent_review: Fixed reviewer Pass with no P0/P1/P2; confirmed the complete surface deletion, robust literal assertion, preserved internal owners and no unrelated restart churn.
  next_action: Include `acce6d9c21cafed20e00e67741186f89f385156f` in the next complete Runtime Capsule with 163–164 and the existing pending low-risk batch.
  validation: Owner passed preload 6/6, app lifecycle 30/30, AppErrorBoundary 6/6, Root Worker build (412 modules) and diff/artifact checks. PM independently inspected the four-file diff and reran preload plus app lifecycle tests (36/36).
  commit: acce6d9c21cafed20e00e67741186f89f385156f

- id: code-health-164-preload-invoke-surface-reachability
  owner: /self/owner_main
  reviewer: pending only if a deletion is approved
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: main
  task_type: bounded_read_only_bridge_surface_audit
  depends_on: code-health-163 established the fixed private renderer/preload entry graph
  files: Root Worker main/preload/renderer invoke-method registry and ambient bridge types only
  base_commit: 6c6d55813
  status: canonical_committed_pending_capsule_delivery
  objective: Compare fixed preload invoke exposure against production renderer consumers and main registrations to find at most one additional provably dead bridge surface with a complete deletion boundary.
  constraints: Read-only. Exclude event subscriptions, browser/terminal view channels, dynamic tool/server requests, documented external/mobile contracts and any method with computed/indirect production use.
  go_gate: GO only when method, exact IPC registration and ambient type are all production-unreachable while the underlying internal behavior has another confirmed owner or is itself dead. Otherwise return NO-GO.
  audit_decision: GO for the renderer bridge `writeConfigValue` surface only. Preload exposes it, main forwards it to `config/value/write` and the ambient type declares it, but workspace production/tests/docs contain no consumer. Settings has used `batchWriteConfig` since its introduction.
  before_after_ownership: Before, Root Worker exposes unused single-value and used batch config writes. After, renderer config mutation is owned only by the used batch bridge; app-server protocol/tests/TUI continue to own and use the native single-value `config/value/write` contract.
  deletion_scope: Remove the preload token, main forwarding registration and ambient method declaration. Extend the existing VM registry test to prove the method and literal channel are absent.
  invariants: Settings batch writes/readback, app-server `config/value/write`, TUI use, config schemas and all recovery/diagnostic surfaces remain unchanged.
  forbidden_path: Do not delete or change app-server single-value write, batch write, config read, `health`, `relaunchApp` or any other bridge surface.
  implementation: Removed the main `codex:writeConfigValue` forwarder, preload invoke token and ambient method declaration. Extended the VM registry test to prove the single-value method is absent, the used batch bridge invokes `codex:batchWriteConfig` with unchanged payload and main cannot register the removed literal channel.
  independent_review: Fixed reviewer Pass with no P0/P1/P2; confirmed the complete three-surface deletion, robust direct/registry literal assertion, preserved app-server contract and no unrelated churn.
  next_action: Include `9455abb0b743d1daf82a62cc2f709dee5d66d930` in the next complete Runtime Capsule with 163 and the existing pending low-risk batch.
  validation: Owner passed preload 6/6, Settings/config 28/28, Root Worker build (412 modules) and diff checks. PM independently reran preload 6/6 and Settings/config 28/28. No tracked build artifacts changed.
  commit: 9455abb0b743d1daf82a62cc2f709dee5d66d930

- id: code-health-163-root-worker-navigation-legacy-reachability
  owner: /self/owner_main
  reviewer: pending only if a deletion is approved
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: main
  task_type: bounded_read_only_frontend_backend_reachability_audit
  depends_on: code-health-160 proved bootstrap/navigation uses the metadata-only listing path
  files: Root Worker Electron main/preload/renderer navigation and bootstrap thread-list wrappers plus their focused tests only
  base_commit: 284dcf2cf
  status: canonical_committed_pending_capsule_delivery
  objective: Find at most one provably unreachable legacy project/thread listing or eager-hydration path left behind by the metadata-only bootstrap/navigation migration, with an exact deletion boundary.
  constraints: Read-only. Exclude selected-thread hydration, durable restart reconciliation, `/self` materialization, UI redesign and protocol changes.
  go_gate: GO requires registration/export/call-site and test evidence that production cannot reach the candidate, plus a deletion that does not merely move compatibility behavior. Otherwise return NO-GO.
  audit_decision: GO. The renderer-facing `codex:listThreads` IPC handler, preload `listThreads` token and ambient `Window.codexDesktop.listThreads` declaration form one legacy surface with no production renderer consumer. The fixed renderer entry uses `bootstrap()` for navigation inventory, while BrowserWindow isolation prevents an alternate raw IPC route.
  before_after_ownership: Before, renderer exposure includes both bootstrap and an unused direct listThreads surface. After, bootstrap uniquely owns renderer navigation inventory; the internal main `listThreads` helper and thread-list implementation remain reachable and continue serving bootstrap and durable restart recovery.
  deletion_scope: Remove only `ipcMain.handle("codex:listThreads", ...)`, the preload invoke token and the ambient renderer type. Add focused registry/source evidence that bootstrap remains exposed and listThreads is absent.
  invariants: Metadata-only pagination, bootstrap payload shape, sidebar grouping/selection, `/self` materialization, restart recovery and selected-thread hydration remain unchanged.
  forbidden_path: Do not delete or rename the shared main/threadList helpers, change bootstrap/recovery, add an alias, touch generated dist artifacts or treat the private bridge as a public compatibility contract.
  implementation: Removed the main `codex:listThreads` IPC handler, preload invoke token and ambient renderer type. Added a behavior-level preload registry test proving bootstrap still invokes `codex:bootstrap`, the legacy method is absent and main cannot re-register the literal channel. Internal listing helpers and bootstrap/recovery callers remain.
  independent_review: Fixed reviewer found one P2 because the first main-source assertion covered only a direct double-quoted handler; owner strengthened it to reject any `codex:listThreads` literal. Re-review Pass with no remaining findings.
  next_action: Include `0b990eaafc83cd5585ac33a43064fb90c14145c2` in the next complete Runtime Capsule; current installed release remains `sha256:073ca9a6eb13c0b276425e8524fb4e20759f0a95593b07f8b322c64e85a37da7`.
  validation: Owner passed preload 5/5, thread-list 4/4, thread-config 12/12, bootstrap recovery 12/12, renderer policy/sidebar 366/366 and the Root Worker build (412 modules). PM independently reran preload plus thread-list tests (9/9). Build produced no tracked artifact changes.
  commit: 0b990eaafc83cd5585ac33a43064fb90c14145c2

- id: code-health-162-thread-read-without-turns-audit
  owner: /self/owner_main
  reviewer: pending only if an implementation is approved
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: main
  task_type: bounded_read_only_performance_audit
  depends_on: code-health-161 confirmed loaded history ownership is complex and must not be partially redesigned
  files: app-server `thread/read(includeTurns=false)` request path and live/cold read helpers only
  base_commit: a4b2c3a6c
  status: no_go_complete
  objective: Determine whether a thread read that explicitly excludes turns still materializes, clones, normalizes or reads complete live/persisted conversation history that is discarded before response serialization.
  constraints: Read-only. Exclude `includeTurns=true`, turns pagination, lifecycle/source-selection redesign, UI changes and new API/schema.
  go_gate: GO only for a reachable caller/path with `includeTurns=false`, proven avoidable history work, existing metadata ownership sufficient for an equivalent response and a narrow regression seam. Otherwise return NO-GO.
  audit_decision: NO-GO. Reachable callers explicitly pass false, including Root Worker subscription, TUI liveness/session lookup and loaded-subagent backfill. However the response contract still depends on history/display items before turns are omitted: history-first run config, cold usage/context/stats and terminal lifecycle repair, loaded presentation/stats/activity/usage, active subscription/command projection and unknown-role restart facts. Cold native ensure may also materialize/resume the thread before any live check.
  ownership_gap: There is no current metadata-only snapshot/store read carrying all required fields and auto-resume/repair semantics. Skipping persisted history, live display snapshot or ensure would change contract and cross into the deferred lifecycle/source redesign. Avoiding only final turn construction would leave the dominant history I/O/cloning/scans intact and does not satisfy the GO gate.
  next_action: Closed. Any future optimization requires a separately designed equivalent metadata snapshot/index plus explicit cold materialization and lifecycle ownership; do not treat `includeTurns=false` as a metadata-only contract today.
  validation: Read-only loaded native/external and cold path audit completed; existing focused seams were inventoried, but no code or tests changed.
  commit: none

- id: code-health-161-loaded-thread-read-single-snapshot-audit
  owner: /self/owner_main
  reviewer: pending only if an implementation is approved
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: main
  task_type: bounded_read_only_runtime_ownership_audit
  depends_on: none
  files: app-server `thread/read` / `thread/turns/list` processors and provider-neutral live history runtime boundary only
  base_commit: 025e4b756
  status: selector_only_implementation_no_go_reverted
  objective: Determine whether loaded/running thread reads still combine persisted history with separately sampled live fields, or route through storage despite an available live runtime, instead of returning one ordered live-runtime snapshot.
  constraints: Read-only audit. Exclude cold/unloaded restore, thread/list navigation metadata, UI projection and runtime behavior changes.
  go_gate: GO only for a reachable loaded/running path with concrete split-read or storage fallback evidence, a narrow provider-neutral ownership target and a regression seam proving one-snapshot ordering/active-state consistency. Otherwise return NO-GO.
  audit_decision: GO. `thread/read` currently composes live metadata, display snapshot, lifecycle and active facts through separately sampled runtime surfaces, and loaded `includeTurns` still reads persisted history for restart facts. Independently, `thread/turns/list` chooses live-or-store history, then performs a second loaded check to choose projection semantics, creating a concrete load/unload TOCTOU and allowing a single response to mix source and reconstruction mode.
  attempted_slice: Attempted to make `thread/turns/list` source consistency explicit by returning a typed source-selection result and removing response-layer loaded resampling. Review exposed the real transitional `loaded but live display snapshot unavailable` state, so the attempt expanded only as far as a three-state private result and bounded live retry.
  before_after_ownership: Before, history loading selects a source and response construction independently samples loaded state. After, the history loader owns source selection and carries that fact with the items; response construction is a pure projection of the selected source and cannot mix modes within one request.
  no_go_reason: The required existing `thread_turns_list_omits_initial_context_for_fresh_loaded_thread` integration test remained deterministically failing after both two-state and three-state selector designs. Freshly loaded registration/display readiness cannot be modeled safely inside this narrow selector without restoring later resampling, adding waits/checks or changing lifecycle ownership. Continuing would exceed the approved slice.
  deferred_scope: A safe fix must be designed with the complete live snapshot/registration/lifecycle boundary. `thread/read(includeTurns)` persisted restart-history I/O and fully atomic copied lifecycle/runtime/active facts remain part of that separate design.
  forbidden_path: No broad registry/facade, Session handle exposure, schema/UI change, cold-store refactor, thread/read change or speculative multi-lock snapshot.
  recovery: The prematurely created two-state commit `a4c2ade74` was explicitly reverted by `4b996e63249e6fafdbcdb45f9aca273d4cba2a99`. The uncommitted three-state attempt is preserved as `stash@{0}` / `873bcdd328d26f800681c510d1ced8395b5a7fa1` and was not dropped. Tracked worktree and Cargo.lock are clean.
  next_action: Closed as NO-GO for selector-only implementation. Do not reuse the stash as a patch without a new full-boundary design and fresh review.
  validation: Source-selection unit tests and build passed during the attempt, but the mandatory fresh-loaded integration test failed; therefore no implementation is accepted and no Runtime Capsule delivery applies.
  commit: 4b996e63249e6fafdbcdb45f9aca273d4cba2a99

- id: code-health-160-navigation-metadata-only-audit
  owner: /self/owner_main
  reviewer: pending only if an implementation is approved
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: main
  task_type: bounded_read_only_cross_layer_performance_audit
  depends_on: none
  files: Root Worker restart/navigation project-list callers and app-server `thread/list` `useStateDbOnly` request/processor path only
  base_commit: f53bc1c71
  status: no_go_complete
  objective: Determine whether project/sidebar/restart navigation still triggers eager `thread/read(include_history=true)`, rollout loading or per-thread history fallback instead of the metadata-only `thread/list(useStateDbOnly: true)` path.
  constraints: Read-only audit. Trace only navigation/restart list construction and the corresponding app-server request semantics; exclude conversation opening, selected-thread hydration and redesign.
  go_gate: GO only for a concrete reachable navigation path whose required output is already present in state-db metadata and which performs avoidable history/rollout work. Candidate must admit a narrow ownership change with exact behavioral equivalence and focused regression evidence; otherwise return NO-GO.
  audit_decision: NO-GO. Bootstrap, explicit navigation refresh and every pagination request share `buildThreadListParams`, which fixes `useStateDbOnly: true`. The sidebar consumes only metadata already projected from state DB rows plus live metadata/lifecycle overlay. App-server forces `history=None` on that branch and gates per-thread history fallback behind `!useStateDbOnly`; local thread-store uses the state DB list API without rollout scan/repair.
  exclusions_confirmed: `thread/read(includeTurns=true)` fanout is gated durable restart reconciliation with typed recovery facts, not project-list hydration. The only ordinary `thread/read` is selected-thread hydration after selection. Existing `/self` is recognized from list rows; missing `/self` materialization starts a root rather than reading history.
  regression_evidence: Existing focused tests cover `useStateDbOnly: true` on all pages, non-blocking bootstrap recovery, no history/read counter increase on state-db-only listing, sqlite metadata listing after rollout deletion and persisted lifecycle listing for unloaded threads. Git history confirms the optimization landed in `362d9edeef` and was strengthened by `a663a5cc2f` and `ef265de61`.
  next_action: Closed. Do not repeat or manufacture a change without new reachable-path evidence.
  validation: Read-only caller-to-processor audit completed; no code, tests or tracked files changed.
  commit: none

- id: code-health-159-spawn-agent-schema-fixture-repair
  owner: /self/owner_main
  reviewer: /self/owner_main/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: main
  task_type: bounded_test_ownership_repair
  depends_on: code-health-158 observed an existing focused fixture failure after a signature-only None adaptation
  files: `thread-service` built-tools spawn-agent schema test and its tool exposure/config fixture path
  base_commit: 591591ebe
  status: canonical_complete_test_only
  objective: Diagnose the missing spawn_agent schema description and repair the born-broken test at the layer that owns the asserted contract.
  constraints: Test-only; no product, shared fixture or tool exposure/config changes.
  diagnosis: Baseline fixture defect, not product regression or environment drift. The shared thread-service fixture installs `DisabledToolServiceForTests`, whose `model_visible_specs` always returns an empty vector, so the test can never find spawn_agent. The exact test fails identically on code-health-158 parent `586d13d8d`; 158 changed only the added None argument.
  production_evidence: `built_tools` populates `TurnToolInputs.default_agent_type_description`, request wiring forwards it, real tool-service always builds agent specs when visible, and the exact tool-service unit test verifying role help in `agent_type.description` passes.
  implementation_shape: Test-only: rename/narrow the thread-service test to assert custom role text in `TurnToolInputs.default_agent_type_description`; retain the downstream tool-service schema test as the contract owner. Do not instantiate a real tool service or modify the disabled fixture.
  forbidden_path: No product, tool exposure/config, fixture-wide service or assertion-weakening changes.
  implementation: Renamed the thread-service test to identify its owned boundary, removed the impossible disabled-service schema lookup and asserted the exact `custom: {\nCustom agent role.\n}` block in `TurnToolInputs.default_agent_type_description`. The downstream tool-service test remains the schema-injection contract owner.
  independent_review: Fixed reviewer Pass with no P0/P1/P2; confirmed ownership, naming, exact-block assertion strength and strict single-file test-only scope.
  next_action: Complete. Pure test repair requires no Runtime Capsule delivery.
  validation: Diagnosis reproduced the same failure on current and parent commits. Owner and PM each ran the repaired exact thread-service test and downstream exact tool-service schema test (1/1 each, both pass). Targeted rustfmt and diff checks pass; Cargo.lock unchanged.
  commit: 5dd162505ffe34bf9f284fd824ef4c8d0328bf99

- id: code-health-158-turn-local-hotspot-followup
  owner: /self/owner_main
  reviewer: /self/owner_main/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: main
  task_type: bounded_read_only_performance_discovery
  depends_on: code-health-144 and 157 canonical ownership fixes through `8393b74ca`
  files: `codex-rs/thread-service/src/session/turn.rs` normal-turn local CPU/allocation paths only
  base_commit: 9668947b5
  status: canonical_committed_pending_capsule_delivery
  objective: Identify at most one remaining measurable repeated local CPU/allocation hotspot on the normal-turn path with a narrow semantics-preserving owner, or return NO-GO.
  constraints: Read-only discovery; exclude app-mention text borrowing, deterministic input projection reuse, LocalImage timing, compact/recovery, provider/tool side effects and public API/state changes.
  go_gate: Candidate must have proven per-turn frequency and payload scale, eliminate rather than relocate work, preserve exact ordering/content/error/cancellation and admit stable focused evidence. Otherwise NO-GO.
  audit_decision: GO for duplicate skill-name count construction. Normal turn setup builds lowercase counts from the immutable `turn_context.turn_skills.outcome`, while initial and later normal-loop `built_tools` calls rebuild both exact and lowercase maps from the same outcome and discard the exact map.
  before_after_ownership: Before, each applicable `built_tools` rebuild performs another O(S) scan with up to two key-string allocations/hash inserts per enabled skill. After, run-turn-owned lowercase counts are borrowed by initial and normal-loop tool rebuilds; isolated/direct sampling callers retain the existing local fallback.
  implementation_shape: Add an internal optional borrowed lowercase-count argument to `built_tools`. Resolve borrowed-or-owned storage locally without cache/state; wire only the two run-turn calls whose source outcome is identical, while fallback/direct callers and tests pass None.
  invariants: Connector lists, user messages, tool inputs and complete tool assembly are still rebuilt at the same times; only the stable skill-name fact is reused. Skill/app ambiguity, disabled paths, ordering, errors, cancellation, hooks, history and side effects remain exact.
  forbidden_path: Do not reuse connector/tool/user-input state, change `build_skill_name_counts` API, cache across turns or broaden public contracts.
  minimum_regression: Stable helper test proving Some skips builder and None builds once with identical contents; connector/skill conflict behavior and all direct built-tools call sites compile on fallback; normal initial and loop paths pass only the exact same outcome-derived map.
  implementation: `built_tools` accepts an optional borrowed lowercase-count map and resolves it through a lazy borrowed-or-owned helper. Only the two normal-turn calls pass the same outcome-derived map; all isolated callers use None and preserve one fallback build. Connector/user/tool state is still rebuilt.
  independent_review: Fixed reviewer passed the core change and a second pass over four compile-discovered isolated call-site adaptations, confirming each must use fallback and no stale state crosses boundaries.
  next_action: Low-risk normal-turn performance change is canonical committed; include `3695adebd` in the next complete Runtime Capsule.
  validation: Owner passed two helper tests, connector/skill conflict and focused turn-flow tests, thread-service/app-server checks and non-release app-server build. Canonical PM reran the two helper tests (2/2). Workspace-wide fmt remains blocked by unrelated pre-existing agent-runtime/analytics formatting. One existing spawn-agent schema fixture fails to find its tool description; this commit only adds a None argument at that direct caller, while checks/build and other built-tools tests pass, so the baseline gap is recorded separately.
  commit: 3695adebd

- id: code-health-155-plugin-service-source-reachability
  owner: /self/owner_main
  reviewer: not required (discovery-only NO-GO)
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: main
  task_type: bounded_dead_code_discovery
  depends_on: model-service audit closed NO-GO; canonical main `3e37799fe`
  files: tracked direct-child `codex-rs/plugin-service/src/*.rs` files only
  base_commit: 3e37799fe
  status: discovery_complete_no_go
  objective: Classify all 24 plugin-service direct source files by current target/module/test reachability and identify at most one coherent unreachable group, or return NO-GO.
  constraints: Read-only discovery; no plugin manifest/config/install/runtime behavior changes, no nested-directory refactor and no API/performance proposal.
  go_gate: Candidates must be absent from all Cargo targets, module/path/cfg/include/build and non-Rust consumers with clear API replacement ownership or no intended owner. Otherwise NO-GO.
  audit_decision: NO-GO. All 24 direct files are reachable: one lib root, 16 unconditional production modules, one lib-attached cfg-test helper and six explicitly path-attached test modules. Nested remote/add/upgrade directories only close active module edges.
  rejected_path: Do not remove test-named helpers, manager's active nested test aggregator or Bazel-globbed production modules. Plugin-service direct-source deletion is closed.
  next_action: Closed without implementation.
  validation: Complete Cargo target, direct module/test/path, nested-edge, Bazel/build and history inspection; no files changed or tests/builds run.
  commit: progress-only

- id: code-health-156-turn-input-projection-reuse-discovery
  owner: /self/owner_main
  reviewer: not required (discovery-only NO-GO)
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: main
  task_type: bounded_performance_semantics_discovery
  depends_on: code-health-143 identified duplicate normal-turn projection but excluded it from the prior local-only scope; canonical main `0b33055d1`
  files: `codex-rs/thread-service/src/session/turn.rs` and direct pre-turn compaction/tool-input helpers only
  base_commit: 39c6314ff
  status: discovery_complete_no_go
  objective: Determine whether one pure user-input projection can safely serve both authoritative pre-turn compaction tool assembly and later initial tool input without changing ownership or compact/model-visible semantics, or return NO-GO.
  constraints: Read-only discovery; no compact threshold/recovery/state-machine change, no prompt/history content change, no cache or cross-turn state and no external side-effect reorder.
  go_gate: The two projections must be provably identical and shareable within one synchronous ownership boundary; marker/order/error/cancellation behavior must remain exact and a narrow regression can prove one conversion. Otherwise NO-GO.
  audit_decision: NO-GO for universal single projection. `response_input_item_from_user_input` reads, decodes and data-URL encodes each `LocalImage`; the two current calls are separated by tool discovery, pre-turn compact and hooks. Files can appear, disappear or change between calls, so the later persisted/model-visible projection is not structurally guaranteed to equal the earlier tool-assembly projection.
  ownership_finding: For Text, remote Image, Skill, Mention and BrowserAnnotation inputs, the raw input is unchanged and an owned first projection could safely survive awaits and later move into persistence. The blocker is specifically mixed input containing LocalImage.
  forbidden_path: Do not snapshot local files earlier, freeze the first LocalImage result, move projection timing, or change compact/history/prompt semantics. Those are product-contract changes.
  next_action: Closed for universal reuse; a separate tranche may evaluate deterministic-variant-only reuse while preserving LocalImage's current two-read behavior.
  validation: Read-only call-chain, ownership, variant conversion and compact/hook/error/cancellation inspection; no files changed or tests/builds run.
  commit: progress-only

- id: code-health-157-deterministic-turn-input-projection-reuse
  owner: /self/owner_main
  reviewer: /self/owner_main/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: main
  task_type: bounded_performance_semantics_discovery
  depends_on: code-health-156 isolated `LocalImage` as the sole nondeterministic projection variant; canonical main `be7e98626`
  files: `codex-rs/thread-service/src/session/turn.rs` and model-input variant semantics/tests
  base_commit: 5c316a2f5
  status: canonical_committed_pending_capsule_delivery
  objective: Determine whether turns without `LocalImage` can reuse the first owned projection while turns containing any `LocalImage` retain the exact existing second projection timing, or return NO-GO.
  constraints: Read-only discovery; no local-image behavior change, no compact/hook/history/order change, no projection API/cache/state extension and no heuristic beyond exact variant presence.
  go_gate: One simple branch must preserve every variant/path exactly, remove the second conversion for all deterministic inputs, retain it for mixed LocalImage input and admit stable path-count plus structural tests. Otherwise NO-GO.
  audit_decision: GO with a conservative deterministic-variant whitelist. The first owned projection is borrowed only by tool construction and survives compact/hooks; after session-start hooks, deterministic inputs can move its sole response item into the existing persistence path. Any `LocalImage` input must execute the current second conversion at the current point.
  future_variant_policy: Because `UserInput` is non-exhaustive, reuse eligibility must explicitly whitelist currently proven deterministic variants and use a wildcard fallback to second projection. Do not encode open-world “not LocalImage” reuse.
  before_after_ownership: Before, deterministic nonempty turns perform two deep raw-input clones/projections plus a second response-input clone. After, they perform one clone/projection and later move the existing response item; LocalImage/mixed and all unknown future variants preserve both conversions and timing.
  implementation_shape: Add a small private selector with a lazy fallback closure so tests can count fallback invocation without production instrumentation. Keep the first projection, tool construction, compact and hook order unchanged; select/move or reproject immediately before the user-prompt hook.
  invariants: Empty and early-return paths remain exact; LocalImage filesystem races retain the current later read; persisted/model-visible/UI content and tool/skill/plugin ordering remain exact; no borrow crosses await and no cache/state/API is added.
  minimum_regression: Deterministic variant whitelist including 1 MiB Text and mixed inputs; LocalImage/mixed fallback count and mutation race; empty, compact noop/success/error/cancel, session/user hook stops; moved String pointer identity plus structural/persisted/event equality.
  implementation: A private deterministic whitelist and lazy selector move the first one-item projection for current pure variants. `LocalImage` and wildcard future variants execute the exact prior second conversion and clone at the same point before the user-prompt hook.
  independent_review: Fixed reviewer Pass found no P0/P1/P2 issues across whitelist/wildcard policy, LocalImage timing, ownership, one-item invariant, early returns, ordering and stable tests.
  next_action: Low-risk normal-turn performance change is canonical committed; include `8393b74ca` in the next complete Runtime Capsule.
  validation: Owner passed four new focused tests, 12 related turn tests, four compact/turn-flow regressions, checks for thread-service/app-server and non-release app-server build. Canonical PM reran all four new tests (4/4). Tests prove one conversion for deterministic variants, two for LocalImage/mixed, 1 MiB String pointer-preserving move and missing-to-created LocalImage later-read behavior. Only existing linker and future-incompat warnings remain.
  commit: 8393b74ca

- id: code-health-154-model-service-source-reachability
  owner: /self/owner_main
  reviewer: not required (discovery-only NO-GO)
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: main
  task_type: bounded_dead_code_discovery
  depends_on: exact sibling duplicate scan closed NO-GO; canonical main `04309faa5`
  files: tracked direct-child `codex-rs/model-service/src/*.rs` files only
  base_commit: 04309faa5
  status: discovery_complete_no_go
  objective: Build a complete module/test/target reachability classification for the model-service direct source files and identify at most one coherent unreachable group, or return NO-GO.
  constraints: Read-only discovery; no provider/auth/network/catalog behavior changes, no nested-directory refactor and no API/performance proposal.
  go_gate: Candidates must be absent from all lib/bin/test/cfg/path/include/build/non-Rust consumers with clear replacement ownership or no intended owner. Otherwise NO-GO.
  audit_decision: NO-GO. All 32 direct files are reachable: one lib root, 26 unconditionally declared production modules and five explicitly path-attached test modules with 7/2/29/8/4 cases. Nested directory modules only close lib edges and no direct module has platform/feature ambiguity.
  rejected_path: Do not treat production-compiled `test_support.rs`, path-attached tests or inline cfg branches as dead. Model-service direct-source deletion is closed.
  next_action: Closed without implementation.
  validation: Complete Cargo target, direct module/path-test, nested-edge, non-Rust/build and history inspection; no files changed or tests/builds run.
  commit: progress-only

- id: code-health-152-tool-service-source-audit
  owner: /self/owner_main
  reviewer: not required (discovery-only NO-GO)
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: main
  task_type: bounded_dead_code_discovery
  depends_on: context-manager deletion audit closed NO-GO; canonical main `00668aced`
  files: tracked `codex-rs/tool-service/src/*.rs` flat files only
  base_commit: 00668aced
  status: discovery_complete_no_go
  objective: Inventory the tool-service five-file module graph and identify at most one coherent unreachable source group, or return NO-GO.
  constraints: Read-only discovery; no tool dispatch, event, output, session or context behavior changes and no cross-crate refactor proposal.
  go_gate: Candidates must lack Rust/non-Rust consumers with explicit cfg/include/generated evidence and clear ownership. Otherwise NO-GO.
  audit_decision: NO-GO. All five files are unconditionally in the sole lib target's production graph: context, event support, concrete outputs and apply-patch support each have direct live callers, while the API sibling owns only contracts/DTOs rather than duplicate implementations.
  rejected_path: Do not equate private implementation modules with dead code or treat contract/implementation splitting as duplicate ownership.
  next_action: Closed without implementation.
  validation: Complete module/caller, cfg/include, Cargo/build, API ownership and history inspection; no files changed or tests/builds run.
  commit: progress-only

- id: code-health-153-sibling-service-duplicate-scan
  owner: /self/owner_main
  reviewer: not required (discovery-only NO-GO)
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: main
  task_type: bounded_cross_repo_duplicate_discovery
  depends_on: skill-service cleanup pattern plus command/agent/context/tool NO-GO evidence; canonical main `f8acc725b`
  files: Rust source files directly under sibling `codex-rs/*-service/src` and `codex-rs/*-service-api/src` pairs only
  base_commit: c6bf6b556
  status: discovery_complete_no_go
  objective: Use exact content/blob and basename evidence to identify at most one further coherent group of duplicate service/API sources, then prove the non-API copies unreachable; otherwise return NO-GO.
  constraints: Read-only discovery; exact sibling pairs only, no semantic similarity guessing, no compiled implementation deletion, no behavior/API refactor and no previously closed crates.
  go_gate: Candidate copies must be exact blobs or byte-identical, the service-side copies must lack module/non-Rust consumers, and API owners must be active. Otherwise NO-GO.
  audit_decision: NO-GO. Across 12 real service/API sibling pairs, 16 same-basename direct-source pairs produced zero exact Git blob or byte matches. Independent `cmp` verification confirmed the empty candidate set, so no reachability promotion was allowed.
  rejected_path: Do not infer duplicates from semantic similarity, different basenames or nested files, or conflate API contracts with service implementations.
  next_action: Closed without implementation.
  validation: Read-only pair enumeration, blob hashing and independent byte comparison; no files changed or tests/builds run.
  commit: progress-only

- id: code-health-151-context-manager-source-audit
  owner: /self/owner_main
  reviewer: not required (discovery-only NO-GO)
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: main
  task_type: bounded_dead_code_discovery
  depends_on: agent-runtime deletion audit closed NO-GO; canonical main `3d6d85215`
  files: tracked `codex-rs/context-manager/src/*.rs` flat files only
  base_commit: 3d6d85215
  status: discovery_complete_no_go
  objective: Inventory the context-manager nine-file module/test graph and identify at most one coherent unreachable source/test group, or return NO-GO.
  constraints: Read-only discovery; no compact, normalization, history, model-visible context or update semantics changes and no performance proposal.
  go_gate: Candidates must lack Rust/non-Rust consumers with explicit test/path/generated evidence; any reachable compact/history test asset is retained. Otherwise NO-GO.
  audit_decision: NO-GO. All nine files are reachable from the sole lib target or active parent test modules. `normalize.rs` is an internal dependency of history despite no public re-export; compact/history test files carry 10 and 72 active cases respectively.
  rejected_path: Do not remove internal-only normalize code, active path-attached tests or any compact/history/context update owner. Context-manager deletion is closed without new graph evidence.
  next_action: Closed without implementation.
  validation: Complete module/test/caller, Cargo consumer, non-Rust/build and history inspection; no files changed or tests/builds run.
  commit: progress-only

- id: code-health-150-agent-runtime-flat-source-audit
  owner: /self/owner_main
  reviewer: not required (discovery-only NO-GO)
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: main
  task_type: bounded_dead_code_discovery
  depends_on: independent of command-service NO-GO; canonical main `24387d0d4`
  files: tracked `codex-rs/agent-runtime/src/*.rs` flat files only
  base_commit: 24387d0d4
  status: discovery_complete_no_go
  objective: Inventory the agent-runtime flat module/test graph and identify at most one coherent group of unreachable split-era source or test copies, or return NO-GO.
  constraints: Read-only discovery; no goal lifecycle/state, role, registry, status or tool-session behavior changes; no cross-crate refactor proposal.
  go_gate: Candidates must lack Rust/non-Rust consumers, have clear canonical ownership and preserve any unique dormant tests; cfg/test/path modules require explicit proof. Otherwise NO-GO.
  audit_decision: NO-GO. All fifteen files are reachable from the sole lib target. The two separate test files are actively attached (`registry.rs` path module and lib-level role config tests), other modules contain live inline tests, and no sibling API crate owns duplicate implementations.
  rejected_path: Do not remove cfg-test modules, goal/registry/role/status/tool-session owners, or their compile-data-backed resources. Agent-runtime deletion is closed without new module-graph evidence.
  next_action: Closed without implementation.
  validation: Complete fifteen-file module/test/resource, Cargo consumer, symbol owner, build/Bazel and history inspection; no files changed or tests/builds run.
  commit: progress-only

- id: code-health-149-command-service-flat-source-audit
  owner: /self/owner_main
  reviewer: not required (discovery-only NO-GO)
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: main
  task_type: bounded_dead_code_discovery
  depends_on: skill-service cleanup closed at `a7615605a`; independent command-service boundary
  files: tracked `codex-rs/command-service/src/*.rs` flat files only
  base_commit: 23bfdc14a
  status: discovery_complete_no_go
  objective: Inventory the command-service flat module graph and identify at most one coherent group of unreachable split-era source copies, or return NO-GO.
  constraints: Read-only discovery; no command execution, permission, process lifecycle or public API behavior changes; no cross-crate performance proposals.
  go_gate: Every candidate must lack Rust/non-Rust consumers and have a clear canonical owner; feature/platform conditional modules and generated/include paths must be proven before deletion. Otherwise NO-GO.
  audit_decision: NO-GO. All ten flat files are reachable: `lib.rs` is the sole Cargo target root and declares the other nine implementation modules unconditionally. Platform cfgs select implementations inside reachable files rather than making files dead, and `command-service-api` owns contracts rather than duplicate execution implementations.
  rejected_path: Do not treat macOS-inactive Windows/Linux branches as dead, remove process/shell/runtime modules, or conflate API contract extraction with implementation migration.
  next_action: Closed without implementation; do not reopen command-service flat source deletion without new module-graph evidence.
  validation: Complete ten-file module, symbol, cfg/platform, Cargo target, non-Rust consumer and split-history inspection; no files changed or tests/builds run.
  commit: progress-only

- id: code-health-148-skill-service-residual-source-audit
  owner: /self/owner_main
  reviewer: /self/owner_main/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: main
  task_type: bounded_dead_code_discovery
  depends_on: code-health-146/147 canonical deletions through `8ab3cf736`
  files: remaining tracked `codex-rs/skill-service/src/*.rs` files only
  base_commit: 59a46567a
  status: canonical_committed_pending_capsule_delivery
  objective: Audit the remaining flat source files against the current module/test graph and identify at most one further coherent group of unreachable split-era residuals, or return NO-GO.
  constraints: Read-only discovery; do not re-audit deleted files, recurse into other crates, propose behavioral refactors or treat reachable `#[path]` tests as dead.
  go_gate: Every candidate must lack Rust and non-Rust consumers and have a clear canonical owner or no intended owner; any dormant unique coverage or ambiguous generated/script use forces NO-GO for that file.
  audit_decision: GO for the single remaining residual group: `config_layers.rs`, `config_rules.rs`, `env_var_dependencies.rs` and `model.rs` (534 lines). The other seven flat files are reachable through the lib root, active parent test modules or the `remote-http` feature and are explicitly retained.
  before_after_ownership: Before, four split-era uncompiled copies coexist with API owners and the model/config-layer copies have drifted. After, only `skill-service-api` owns those contracts; skill-service retains its seven compiled production/test files.
  coverage_boundary: `config_rules` and `env_var_dependencies` are identical blobs; API model is a superset. The only extra in stale `config_layers` is an unreachable cfg-test conversion, while reachable loader code already implements and tests the same layer projection. No dormant test case requires migration.
  implementation_shape: Delete exactly the four approved files. Do not change or delete lib/loader/loader_tests/manager/manager_tests/remote/system, Cargo, BUILD or API files.
  implementation: Deleted exactly the final four residual copies (534 lines) while retaining the seven reachable flat production/test/feature files.
  independent_review: Fixed reviewer Pass confirmed exact deletion, retained set, API canonical ownership, the reachable config-layer test helper equivalence and preservation of feature-gated remote plus active test attachments.
  next_action: Skill-service flat source cleanup is closed and canonical; include `a7615605a` in the next complete Runtime Capsule and do not reopen this directory without new evidence.
  validation: Owner passed both complete crate suites (61/61 and 52/52), checks, reference scans and non-release app-server build. Canonical PM verified exact deletes/retained set and reran both crate checks with `--locked`. Bazel retains the known external BuildBuddy API-key gap.
  commit: a7615605a

- id: code-health-147-remove-orphaned-skill-service-tests
  owner: /self/owner_main
  reviewer: /self/owner_main/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: main
  task_type: bounded_dead_test_discovery
  depends_on: code-health-146 canonical `bb4afd454`; parent modules deleted after proof of unreachability
  files: `codex-rs/skill-service/src/injection_tests.rs`, `codex-rs/skill-service/src/invocation_utils_tests.rs`
  base_commit: 80bf28528
  status: canonical_committed_pending_capsule_delivery
  objective: Prove the two residual test files are unreachable orphaned copies whose active equivalents live in `skill-service-api`, then delete them; otherwise return NO-GO.
  constraints: Discovery first; no deletion of API tests, no production/Cargo/BUILD/module changes and no unrelated cleanup.
  go_gate: Both files must lack any reachable parent/path/include consumer, their active test coverage must be mapped to API equivalents, and deletion must preserve both crate test inventories. Otherwise NO-GO.
  audit_decision: GO for both files. Their sole dead parent `#[path]` declarations were removed in code-health-146, neither is an integration-test target, and no other path/include/script/codegen consumer exists.
  coverage_equivalence: Each orphan is byte-identical to its active `skill-service-api` counterpart: injection tests share blob `1d4191de...` with 22 tests, and invocation utility tests share blob `ec7f7cc8...` with 10 tests. There is no unique dormant coverage to migrate.
  before_after_ownership: Before, 597 lines of unreachable duplicate tests misleadingly coexist beside active API tests. After, only the compiled API parent modules and their canonical test files own the 32 cases.
  implementation_shape: Delete exactly the two orphan files; no API test, Cargo, BUILD, lib root or production edit.
  implementation: Deleted exactly the two orphaned copies (597 lines); active API parent modules and canonical test files remain unchanged.
  independent_review: Fixed reviewer Pass confirmed the exact deletion diff, absent consumers, retained API path attachments and identical pre-delete blobs with all 22+10 cases preserved.
  next_action: Pure dead-test deletion is canonical committed; include `8ab3cf736` in the next complete Runtime Capsule.
  validation: Owner passed both complete crate suites (61/61 and 52/52), checks, reference scans and non-release app-server build, including focused API injection 22/22 and invocation 10/10. Canonical PM reran those focused suites at 22/22 and 10/10. Bazel retains the code-health-146 external BuildBuddy API-key gap and was not redundantly retried.
  commit: 8ab3cf736

- id: code-health-145-skill-render-hotspot-discovery
  owner: /self/owner_main
  reviewer: not required (discovery-only NO-GO)
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: main
  task_type: bounded_read_only_performance_discovery
  depends_on: code-health-144 canonical `2dbb789f86`; exclude its borrowed app-mention contract
  files: `codex-rs/skill-service/src/{render,injection,invocation_utils,mention_counts}.rs` and direct production callers
  base_commit: 26e77a436
  status: discovery_complete_no_go_stale_scope
  objective: Identify at most one measurable repeated local CPU/allocation hotspot in normal-turn skill selection or rendering, or return NO-GO.
  constraints: Read-only discovery; exclude loader/config/filesystem/remote paths, app-mention text ownership, model-context compaction, protocol/API/cache/state changes and speculative indexing.
  go_gate: Candidate must have real per-turn frequency and payload scale, exact before/after ownership, preserved ordering/content/error semantics, narrow files and stable focused evidence. Otherwise NO-GO.
  audit_decision: NO-GO because the four scoped implementation files are stale, uncompiled copies after the split to `skill-service-api`. `skill-service/src/lib.rs` re-exports the API render module inline and declares none of the other files; repository production callers resolve to the API crate. The only runtime near-candidate, repeated skill-name count construction, therefore lies outside this tranche and lacks production-scale evidence.
  rejected_path: Do not optimize stale files, widen into repeated-count public API changes without profiling, or treat retry/compact rebuilds as normal-turn evidence.
  next_action: Closed as NO-GO; separately verify whether the four uncompiled residual files can be deleted as dead code.
  validation: Read-only module, symbol, caller and history inspection; no product files changed and no tests or builds run.
  commit: progress-only

- id: code-health-146-remove-stale-skill-service-sources
  owner: /self/owner_main
  reviewer: /self/owner_main/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: main
  task_type: bounded_dead_code_discovery
  depends_on: code-health-145 stale-scope finding; canonical main `cb0442504`
  files: `codex-rs/skill-service/src/{render,injection,invocation_utils,mention_counts}.rs`
  base_commit: 29969c4da
  status: canonical_committed_pending_capsule_delivery
  objective: Prove the four post-split source files are unreachable from builds, tests, scripts and generated/include paths, then delete exactly those proven-dead files; otherwise return NO-GO.
  constraints: Discovery first; no API or replacement implementation changes, no deletion of tests still compiled, no Cargo/module reshaping and no unrelated cleanup.
  go_gate: Each file must lack module/include/path references and its production symbols must be owned by `skill-service-api`; deletion must leave workspace check/tests unchanged. Otherwise NO-GO.
  audit_decision: GO for all four files. `render.rs` is shadowed by an inline API re-export module; the other three have no module declaration. Cargo metadata shows only lib targets rooted at `src/lib.rs`, production symbols resolve to `skill-service-api`, and no include/path, build script, codegen, documentation or exact-path consumer exists.
  before_after_ownership: Before, four tracked post-split implementation copies exist outside the compiled module graph and have begun to drift. After, only the compiled `skill-service-api` implementations own render, injection, invocation utilities and mention counts.
  bazel_boundary: A broad `src/**/*.rs`/`compile_data` glob mechanically declares the files as inputs but has no path- or content-specific consumer; deletion only shrinks the glob. No BUILD edit is required.
  implementation_shape: Delete exactly the four approved files. Do not delete the similarly unreachable `skill-service/src/injection_tests.rs` or `invocation_utils_tests.rs` in this tranche, and do not change Cargo, BUILD, modules or APIs.
  implementation: Deleted exactly the four approved files, removing 2,255 lines. Cargo, BUILD, lib roots, canonical API implementations and adjacent residual test files remain unchanged.
  independent_review: Fixed reviewer Pass independently confirmed the unreachable module graph, lack of exact non-Rust consumers, canonical API ownership and exact deletion-only diff.
  next_action: Pure dead-code deletion is canonical committed; include `bb4afd454` in the next complete Runtime Capsule.
  validation: Owner passed both crate checks, 61 skill-service-api tests, 52 skill-service tests, reference scans and non-release app-server build. Canonical PM rechecked the exact deletion set and passed both crate checks with `--locked`. Bazel 9 started but external `v8+` repository resolution failed before target analysis because BuildBuddy lacked an API key; this is recorded as an external validation gap, not a pass.
  commit: bb4afd454

- id: code-health-143-thread-session-local-hotspot-discovery
  owner: /self/owner_main
  reviewer: not required (discovery-only NO-GO)
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: main
  task_type: bounded_read_only_performance_discovery
  depends_on: code-health-142 canonical `578458c42`; exclude its usage replay identity owner
  files: `codex-rs/thread-service/src/session` production code, excluding provider requests, tool/command execution, model-context compact/recovery, event delivery fan-out and external side effects
  base_commit: 51ce6cd92
  status: discovery_complete_no_go
  objective: Identify at most one measurable repeated local CPU/allocation or copied-read hotspot on a normal turn/session path with a narrow existing owner, or return NO-GO.
  constraints: Read-only discovery; no product edits, protocol/schema/API/cache/state-machine changes, side-effect concurrency, recovery semantics or speculative abstraction.
  go_gate: Candidate must have a real repeated-work input and hot caller, preserve exact ordering/error/cancellation/model-visible semantics, fit one local owner and admit focused stable evidence. Otherwise NO-GO.
  audit_decision: NO-GO. The closest normal-turn duplicate projection in `session/turn.rs` crosses the explicitly excluded authoritative pre-turn compaction boundary. App-mention scanning clones all text to satisfy a cross-crate owned-string API; removing it requires a separately scoped API/caller audit. Steer/queue clones preserve telemetry and realtime side-effect ordering, event clones serve fan-out, and remaining history clones are required owned snapshots or excluded recovery/compact paths.
  rejected_path: Do not reuse the pre-compaction input projection across its ownership boundary, move steer/realtime side effects, alter event fan-out, or shift clones without eliminating ownership.
  next_action: Closed as NO-GO; evaluate the app-mention string ownership boundary only as a separate explicit cross-crate discovery.
  validation: Read-only production/caller/test/history inspection; no product files changed and no tests or builds run.
  commit: progress-only

- id: code-health-144-app-mention-borrowed-input-discovery
  owner: /self/owner_main
  reviewer: /self/owner_main/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: main
  task_type: bounded_cross_crate_api_performance_discovery
  depends_on: code-health-143 NO-GO; canonical main `dd20c71b2`
  files: `skill-service-api` explicit app-id collection contract and all production callers, especially `thread-service/src/session/turn.rs`
  base_commit: 09d16ffae
  status: canonical_committed_pending_capsule_delivery
  objective: Determine whether the app-mention scanner can accept borrowed text without cloning every `UserInput::Text`, with a complete caller inventory and no semantic or public-contract regression, or return NO-GO.
  constraints: Read-only discovery; no product edits, unrelated skill API redesign, input parsing changes, cache/state changes or model-context/compaction work.
  go_gate: All callers and implementations must be enumerable; a borrowed slice/iterator contract must be simpler than existing ownership, eliminate real O(total text bytes) cloning, preserve ordering/duplicates/errors and admit narrow focused tests. Otherwise NO-GO.
  audit_decision: GO. The synchronous pure scanner has exactly two production callers, both of which clone source-owned text solely to satisfy `&[String]`: normal turn `UserInput::Text` scanning and `ResponseItem` skill-item scanning. Neither borrow crosses an await or is stored.
  before_after_ownership: Before, each source owner retains its strings while creating a second owned `Vec<String>`; the scanner immediately reads it. After, callers collect `Vec<&str>` and the existing API accepts `&[&str]`, leaving string ownership solely with the input/history objects and reducing O(total text bytes) copying to O(message count) pointer collection.
  api_decision: Directly narrow the existing public signature rather than add an owned compatibility wrapper. The crate is a workspace `0.0.0` path dependency, all repository callers are enumerated, and no publish/release usage was found. Keep public iterator/generic complexity out of the contract; use a private iterator helper only if needed to share the unchanged parser.
  implementation_shape: Change `app_mentions.rs`, both callers there and `thread-service/src/session/turn.rs`; preserve the existing re-export name. Do not alter public tool-mention helper signatures or parsing behavior.
  invariants: Mention parsing, case/path handling, ambiguity rules, dedupe, mixed-input filtering, connector/skill snapshot timing, errors, cancellation, compact/model-visible/event ordering remain exact. Borrows stay within one synchronous call.
  minimum_regression: Empty, known plain/link, 1 MiB tail mention, repeated/multi-message, reordered input, unknown/plugin path, ambiguity and empty connectors; retain skill-item coverage and verify mixed turn input filtering without introducing test-only production abstraction.
  implementation: The existing scanner now accepts `&[&str]`; ordinary-turn and skill-item callers borrow source-owned text via `as_str()`. A private iterator helper preserves the existing parser while other public mention helper signatures remain unchanged.
  independent_review: Fixed reviewer Pass found no borrow-lifetime, parser, dedupe, unknown-app, skill-conflict or event-order regression and confirmed no borrow crosses await or storage.
  next_action: Low-risk ownership/performance change is canonical committed; include `2dbb789f86` in the next complete Runtime Capsule.
  validation: Owner passed 12 app-mention tests, checks for skill-service-api/thread-service/app-server, targeted formatting, diff checks and non-release app-server build. Canonical PM verified the complete symbol caller set and reran all 12 app-mention tests. Cargo.lock ordering noise was restored.
  commit: 2dbb789f86

- id: code-health-140-app-server-core-hotspot-discovery
  owner: /self/owner_main
  reviewer: not required (discovery-only NO-GO)
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: main
  task_type: bounded_read_only_performance_discovery
  depends_on: canonical main `5a209b46b`; excludes request-processor and prior code-health owners
  files: `codex-rs/app-server/src` production modules outside `request_processors`, excluding listener/connection delivery, thread archive/deletion teardown and external side-effect orchestration
  base_commit: 5a209b46b
  status: discovery_complete_no_go
  objective: Identify at most one high-leverage serial read-only/runtime-state hotspot with a narrow existing owner and safe measurable reduction, or return NO-GO.
  constraints: Read-only discovery; no product edits, no protocol/schema/API/cache/state-machine change, no parallel external side effects, listener delivery or teardown work.
  go_gate: Candidate must have real N-dependent awaits or repeated heavy work, explicit input bound/source, preservable order/error/snapshot contract, simplest sufficient existing-boundary implementation and focused tests. Otherwise NO-GO.
  audit_decision: NO-GO. The sole near-candidate was `models.rs::supported_models`, which serially awaits up to N provider catalog reads in stable provider order. Its `OnlineIfUncached` boundary can issue provider HTTP requests, retries and telemetry and can persist the OpenAI model cache, so ordered bounded concurrency would still parallelize external work, widen cancellation side effects and alter auth/cache timing. Default configurations also provide insufficient evidence of multiple high-latency providers. Other inspected loops were existing bounded work, synchronous projection, connection/listener delivery, teardown or command side effects.
  rejected_path: Do not parallelize provider model catalog reads, add an auth/config snapshot or cache coordination API for this speculative workload, or revisit MCP refresh, outgoing fan-out, listener teardown or request-processor owners.
  next_action: Closed as NO-GO; no product implementation or review.
  validation: Read-only production/caller/test/history inspection; no files changed and no tests or builds run.
  commit: progress-only

- id: code-health-141-core-local-hotspot-discovery
  owner: /self/owner_main
  reviewer: not required (discovery-only NO-GO)
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: main
  task_type: bounded_read_only_performance_discovery
  depends_on: code-health-140 NO-GO; canonical main `971f04cfa`
  files: `codex-rs/core/src` production code, excluding provider transport/retry, model-context compaction/recovery state machines, tool execution side effects and prior code-health owners
  base_commit: 541c69617
  status: discovery_complete_no_go_scope_absent
  objective: Identify at most one measurable local CPU/allocation or repeated-read hotspot on a bounded request/turn path with a narrow existing owner, or return NO-GO.
  constraints: Read-only discovery; no product edits, protocol/schema/API/cache/state-machine changes, provider/network concurrency, recovery semantic changes or speculative abstraction.
  go_gate: Candidate must show real repeated work or allocation scaling with an identified input, preserve exact ordering/error/model-visible context semantics, fit one narrow owner and admit focused regression or benchmark evidence. Otherwise NO-GO.
  audit_decision: NO-GO because the specified `codex-rs/core/src` scope does not exist at either the product baseline or current HEAD. Historical commit `8a298e0e1b` split and deleted the old core crate; its responsibilities now span several narrow crates. Expanding the task implicitly would violate the bounded single-owner scope and collide with explicit provider, recovery and tool-execution exclusions.
  next_action: Closed without implementation; select one current narrow crate as a new tranche.
  validation: Filesystem, tree and history existence checks only; no product files changed and no tests or builds run.
  commit: progress-only

- id: code-health-142-thread-history-local-hotspot-discovery
  owner: /self/owner_main
  reviewer: /self/owner_main/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: main
  task_type: bounded_read_only_performance_discovery
  depends_on: code-health-141 scope correction; canonical main `10aad8976`
  files: `codex-rs/thread-history/src` production code only
  base_commit: 21d11d413
  status: canonical_committed_pending_capsule_delivery
  objective: Identify at most one measurable repeated local CPU/allocation/read hotspot on a history projection or persistence-boundary preparation path with a narrow existing owner, or return NO-GO.
  constraints: Read-only discovery; no product edits, storage schema/API/cache changes, model-context or compact semantics, loaded/live history authority changes, external side effects or speculative indexes.
  go_gate: Candidate must show real repeated work scaling with an identified input, preserve exact item ordering/content/error/snapshot semantics, fit the existing crate boundary and admit focused non-wall-clock evidence. Otherwise NO-GO.
  audit_decision: GO for cold resume/fork usage attribution. `ThreadHistoryBuilder::active_turn_snapshot()` deep-clones the complete active `Turn`, including all item payloads, while `latest_usage_turn_id_from_rollout_items()` consumes only the turn id and separately reads its position. Token and context usage replay each repeat this work, and multiple usage markers repeat it again.
  before_after_ownership: Before, thread-history owns the active turn but app-server requests an owned display snapshot merely to derive identity. After, thread-history exposes one narrow borrowed active-turn identity read returning id plus position atomically; app-server clones only the id before mutating the builder. Full snapshot remains for callers that require it.
  implementation_shape: Add one metadata accessor in `thread-history/src/lib.rs`; update only usage attribution in `context_usage_replay.rs` to sample it before `handle_rollout_item`. No cache, index, reducer or broad API abstraction.
  invariants: Usage markers remain attributed to the turn active immediately before processing the marker; explicit id and position fallback semantics remain exact; history item content/order/duplicates/errors, display/model visibility, cold/live authority and reducer behavior do not change.
  forbidden_paths: Do not remove or alter the existing full snapshot API, cache identity, index turn items, change compact/quarantine/recovery, persistence/schema/protocol or loaded/live history routing, or expand into unrelated scans.
  minimum_regression: Thread-history empty/current/finished identity states; app-server explicit-id and generated-id position fallback; repeated markers with a large turn payload; N=0/1/large item counts; structural output equality and marker-before-mutation ownership.
  implementation: `ThreadHistoryBuilder::active_turn_identity()` returns a borrowed id and atomic position for pending or last-finished turns. Usage attribution samples it before reducer mutation and owns only the id; `active_turn_position()` reuses the accessor while the full snapshot API remains unchanged.
  independent_review: Fixed reviewer passed the production change and a follow-up nonzero pending-position test. A non-blocking P2 notes behavior tests cannot mechanically detect future reintroduction of the deep clone; no brittle source scan, benchmark dependency or production instrumentation was added.
  next_action: Low-risk performance change is canonical committed; include `578458c42` in the next complete Runtime Capsule.
  validation: Owner passed 1 thread-history identity test, 3 context attribution tests, 2 token attribution tests, related crate checks, targeted formatting and a non-release app-server build. Canonical PM reran the identity test (1/1) and all replay attribution tests (5/5). Existing linker `__eh_frame` and proc-macro future-incompat warnings remain; Cargo.lock ordering noise was restored.
  commit: 578458c42

- id: code-health-139-app-server-request-hotspot-discovery
  owner: /self/owner_main
  reviewer: /self/owner_main/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: main
  task_type: bounded_read_only_performance_discovery
  depends_on: canonical main `cf4c3b459`; independent of state batching tranche
  files: remaining `codex-rs/app-server/src/request_processors` production paths excluding start/resume active-subscription work and previously rejected outgoing fan-out
  base_commit: cf4c3b459
  status: canonical_committed_pending_capsule_delivery
  objective: Identify at most one high-leverage N-dependent serial runtime/state/network hotspot with a narrow request-owner boundary and measurable safe before/after, or return NO-GO.
  constraints: Read-only discovery; no product edits, no provider/protocol/schema/state-machine change, no detached-task semaphore-only proposal, no removal of the second resume state read and no outgoing fan-out batching.
  go_gate: Candidate must have real production N-dependent awaits or repeated heavy work, exact ordering/error/partial-effect contract, a simplest sufficient existing-boundary fix and focused regression matrix. Otherwise NO-GO.
  audit_decision: GO for `FeedbackRequestProcessor::feedback_attachment_paths`. Feedback upload fixes the root-plus-descendant ID order, then resolves each rollout path serially through live-first and optional cold-state fallback before one final network upload. Subtrees have no hard bound and history records hundreds of descendants.
  before_after_ownership: Before: one subtree await and one set-based log query, then N..2N strictly serial rollout runtime/state awaits. After: the same calls issued as ordered `buffered(8)` waves; each item retains serial live-then-state fallback, and attachment building plus the single upload remain after all resolutions.
  implementation_shape: Single-file change in `feedback_processor.rs`: add a private concurrency bound and ordered futures stream, collect `Vec<Option<PathBuf>>`, then feed the existing builder in original thread order. Do not change runtime/state APIs, subtree selection, caps, guardian/extra ordering or upload.
  invariants: `include_logs=false` performs zero subtree lookups; live hit skips state; live None/Err falls back once; per-item errors stay best-effort; output and first-seen dedupe follow input order; subtree then guardian then extra priority remains exact; only read-only lookups overlap and network upload stays single and last.
  forbidden_paths: Do not restore an attachment-count cap, use unordered collection, parallelize guardian/upload/external side effects, change thread archive/deletion/connection listener paths or revisit code-health-124 through 126.
  implementation: One file, +323/-28 including focused tests. A private concurrency constant and file-local resolver use ordered `buffered(8)` around the complete per-item live-first/state-fallback unit; all results are collected before the unchanged builder, guardian, extra and upload sequence.
  independent_review: Fixed reviewer identified two P1 test races in round one (started-only wave synchronization and sleep-based completion inference). The owner replaced them with explicit completion barriers and per-item Semaphore plus acknowledgement. A later source-contract self-match was fixed by scanning production source only. Final Pass found no remaining issue.
  next_action: Low-risk app-server performance change is canonical committed and validated; include `72fabf3b6` in the next complete Runtime Capsule.
  validation: Owner and canonical PM each passed 10 focused `feedback_` tests. Owner passed targeted rustfmt, `cargo check -p app-server`, non-release app-server debug build and diff checks; PM reran the debug app-server build successfully. Tests prove N=17 waves, max in-flight greater than one and at most eight, input order under controlled out-of-order completion, live/fallback/error paths, include-logs guard, first-seen priorities and upload-after-aggregation. Only existing linker `__eh_frame` and proc-macro future-incompat warnings remain; Cargo.lock ordering noise was restored.
  delivery: `pending_capsule_delivery` from canonical commit `72fabf3b6`; current installed release remains `sha256:073ca9a6eb13c0b276425e8524fb4e20759f0a95593b07f8b322c64e85a37da7` from source `aae168a059e81df32985497572b4571bf811a2ee`.
  commit: canonical `72fabf3b6`

- id: code-health-138-remaining-state-runtime-hotspot-discovery
  owner: /self/owner_main
  reviewer: pending only if implementation is approved
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: main
  task_type: bounded_read_only_performance_discovery
  depends_on: canonical main `a4083e0d0`; excludes code-health-129 through 137 owners
  files: remaining `codex-rs/state/src/runtime` production modules excluding recently changed `threads.rs`, `memories.rs`, `agent_jobs.rs` and already set-based `logs.rs`
  base_commit: a4083e0d0
  status: no_go_complete
  objective: Identify at most one remaining high-leverage serial database/serialization hotspot with a narrow existing owner, measurable before/after cost and preservable contract, or return NO-GO for this bounded scope.
  constraints: Read-only discovery only; no product edits, no broad refactor, no schema/index/API/cache/state-machine proposal and no reuse of previously rejected code-health-123 through 128 directions.
  go_gate: Candidate must show a real N-dependent production cost, a single narrow owner, exact semantic and rollback/concurrency invariants, a simplest sufficient implementation shape and focused regression matrix. Otherwise NO-GO.
  audit_decision: NO-GO. The remaining allowed modules contain no independent N-dependent production database owner: backfill is singleton state with one or two awaits; remote control is one enrollment key; goals are per-thread point operations with constant readback; api is a typed facade whose O(N) conversions each feed one set-based call owned by excluded thread/memory/log modules.
  closest_candidate: `api.rs::mark_global_phase2_job_succeeded` clones/collects N outputs before one database await, but changing it would cross the freshly modified memory DTO/API boundary for an allocation-only gain. `insert_logs` conversion similarly belongs to the already set-based logs owner. Neither satisfies the leverage or boundary gate.
  before_after_ownership: No legal narrow owner exists in this bounded scope; any proposal would be an O(N) allocation micro-optimization, cross-layer DTO redesign or repetition of an excluded direction.
  next_action: Close this discovery with no implementation, review or tests; move capacity to a different runtime boundary.
  validation: Read-only inspection of production functions, callers and tests in `api.rs`, `backfill.rs`, `goals.rs` and `remote_control.rs`; no file changes or commands requiring validation.
  commit: none

- id: code-health-137-thread-subtree-delete-batching-audit
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-137-thread-subtree-delete-batching-audit
  task_type: bounded_read_only_transactional_delete_audit
  depends_on: canonical main `b5374c8f9`; follows code-health-136 but owns only the preceding edge/thread DELETE loops
  files: `codex-rs/state/src/runtime/threads.rs::delete_thread_subtree`, direct callers and focused deletion tests only
  base_commit: b5374c8f9
  status: canonical_merged_pending_capsule_delivery
  objective: Determine whether the two ordered N-statement edge/thread DELETE loops can be narrowed to conservative set-based or chunked deletes while preserving edge coverage, duplicate/missing input, returned count, FK/cascade interactions, rollback and the now-batched tombstone phase.
  constraints: Read-only audit first; no change to final tombstone upserts, transaction mode, schema/API/state machine, caller ordering or other deletion paths.
  go_gate: Prove internal/external spawn-edge deletion, duplicate IDs across chunks, unique actual-thread count, missing IDs, parameter limits, FK/cascade behavior and failure rollback before and between delete phases. Otherwise return NO-GO.
  audit_decision: GO for both loops as two separate retained phases. Spawn edges have no FK/DELETE trigger; dependent thread tables use ON DELETE CASCADE and threads have no DELETE trigger. Batched deletes target the same edge and thread row sets inside the original immediate transaction.
  before_after_ownership: Before: N two-bind edge DELETE executions followed by N one-bind thread DELETE executions. After: `ceil(N/100)` edge DELETEs with child/parent IN predicates and at most 200 binds, followed by `ceil(N/100)` thread DELETEs with at most 100 binds and per-chunk rows-affected accumulation. Final tombstone chunks remain unchanged.
  implementation_shape: Add one file-private 100-ID delete chunk bound. Preserve the two distinct loops/phases; build QueryBuilder DELETEs directly in each. Do not merge phases, introduce temporary tables or touch final tombstones.
  invariants: Internal/cross-chunk and incoming/outgoing target edges are removed while unrelated edges remain; duplicate/missing IDs yield the same unique actual-thread count; FK cascades cover the same rows; any edge, thread or later tombstone failure rolls back every phase.
  implementation: One file. The owner added a private 100-ID delete chunk bound, retained separate edge and thread phases, used child/parent IN predicates for edges and ID IN for threads, and accumulated rows affected per thread chunk. Final tombstone batching remains unchanged.
  independent_review: Fixed reviewer returned final Pass with no blocking or non-blocking finding, confirming bind order, phase ownership, count equivalence, full edge coverage and all three failure rollback positions.
  next_action: Low-risk state delete batching is merged and canonical-validated; include canonical merge `d71da15f9` in the next complete Runtime Capsule.
  validation: Owner passed five focused `delete_thread_subtree` tests and `cargo check -p state`; targeted rustfmt and diff check passed. Canonical main reran all five tests and state check successfully, then passed the complete combined state suite at 166/166 after code-health-137 integration; Cargo.lock ordering noise was restored and diff check passed. Coverage proves all input/count cases, 101 targets, internal/cross-chunk/incoming/outgoing edges with unrelated retention, edge second-chunk rollback, thread second-chunk rollback and the unchanged final tombstone rollback.
  delivery: `pending_capsule_delivery` from canonical merge `d71da15f9`; current installed release remains `sha256:073ca9a6eb13c0b276425e8524fb4e20759f0a95593b07f8b322c64e85a37da7` from source `aae168a059e81df32985497572b4571bf811a2ee`.
  commit: owner `96e968a4a6d9b1d07d406b95e40fce8c860f0b9f`; canonical merge `d71da15f9`

- id: code-health-136-deleted-tombstone-upsert-batching-audit
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-136-deleted-tombstone-upsert-batching-audit
  task_type: bounded_read_only_transactional_write_audit
  depends_on: canonical main `9e191265b`; follows code-health-132 audit but owns only the final Deleted tombstone upsert loop
  files: `codex-rs/state/src/runtime/threads.rs::delete_thread_subtree`, direct callers and focused deletion tests only
  base_commit: 9e191265b
  status: canonical_merged_pending_capsule_delivery
  objective: Determine whether the final per-thread Deleted tombstone targeted-upsert loop can be conservatively chunked without changing preceding edge/thread DELETE ordering, returned delete count, duplicate-ID behavior, timestamp or full transaction rollback.
  constraints: Read-only audit first; no batching or reordering of edge/thread DELETEs, no change to rows-affected accumulation, transaction mode, schema/API/state machine or other deletion paths.
  go_gate: Prove duplicate input effects on DELETE count and tombstones, existing state overwrite, missing threads, empty input, timestamp, bind limits and later-chunk failure rollback of all preceding deletes. Otherwise return NO-GO.
  audit_decision: GO. `BEGIN IMMEDIATE` owns ordered edge DELETEs, ordered thread DELETEs with rows-affected accumulation, then one timestamp and targeted Deleted tombstone upserts. The final loop does not affect the returned count; missing IDs still receive tombstones and duplicate IDs repeatedly write the same state/timestamp.
  before_after_ownership: The two DELETE loops remain unchanged. Final tombstones move from N three-bind targeted-upsert executions to `ceil(N/100)` exact multi-row upserts with at most 300 binds in the same transaction and timestamp.
  implementation_shape: Preserve both DELETE loops and count accumulation byte-for-byte. Prebuild owned IDs for only the final loop, then use 100-row QueryBuilder chunks with the exact `ON CONFLICT(thread_id) DO UPDATE SET state=excluded.state, updated_at_ms=excluded.updated_at_ms`.
  invariants: Empty count, unique existing-thread count under duplicates, missing-thread tombstones, existing state overwrite, timestamp and caller result remain exact; any second-chunk error restores all thread rows, spawn edges, old states and earlier tombstones.
  implementation: One file. The owner added a private 100-row tombstone chunk bound, preserved input order through owned IDs and emitted exact targeted multi-row upserts with at most 300 binds after the two unchanged DELETE loops.
  independent_review: Fixed reviewer returned final Pass with no blocking or non-blocking finding and confirmed DELETE/count ownership, conflict semantics, duplicate/missing behavior and full second-chunk transaction rollback evidence.
  next_action: Low-risk state write batching is merged and canonical-validated; include canonical merge `77f932e3f` in the next complete Runtime Capsule.
  validation: Owner passed two focused `delete_thread_subtree` tests and `cargo check -p state`; targeted rustfmt and diff check passed. Canonical main reran both focused tests and state check successfully, then ran the complete combined `state` crate suite at 163/163 after code-health-129 through 136 were integrated; Cargo.lock ordering noise was restored and diff check passed. Coverage proves empty/single/multi, missing and duplicate IDs with exact returned count, all prior states, 101 rows/timestamp, and a second-chunk trigger restoring 101 threads, two edges, the 34/34/33 old-state distribution and earlier tombstones; retry succeeds with count 101 and full deletion.
  delivery: `pending_capsule_delivery` from canonical merge `77f932e3f`; current installed release remains `sha256:073ca9a6eb13c0b276425e8524fb4e20759f0a95593b07f8b322c64e85a37da7` from source `aae168a059e81df32985497572b4571bf811a2ee`.
  commit: owner `e2d2b4c6348612f505e63a71154a359958af5b3c`; canonical merge `77f932e3f`

- id: code-health-135-agent-deletion-extension-insert-batching-audit
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-135-agent-deletion-extension-insert-batching-audit
  task_type: bounded_read_only_concurrent_state_write_audit
  depends_on: canonical main `69dd52722`; follows code-health-132 audit but owns only extension's validated unclaimed INSERT loop
  files: `codex-rs/state/src/runtime/threads.rs::extend_agent_subtree_deletion`, direct callers and focused extension/concurrency tests only
  base_commit: 69dd52722
  status: canonical_merged_pending_capsule_delivery
  objective: Determine whether the already-validated expanded-minus-claimed ordinary INSERT loop can be conservatively chunked without changing claimed Deleting validation, unclaimed absence gate, duplicate-input failure, concurrent extension ownership or rollback.
  constraints: Read-only audit first; no change to BEGIN IMMEDIATE, per-ID validation SELECTs, claimed filtering, caller API/results, admission/set/delete/clear paths or actual deletion.
  go_gate: Prove claimed/expanded subset behavior, missing/non-Deleting claimed conflicts, existing unclaimed conflicts, duplicate expanded IDs, concurrent same/overlap extensions, timestamp, bind limit and later-chunk rollback. Otherwise return NO-GO.
  audit_decision: GO. Empty inputs and claimed-not-in-expanded fail before the transaction. Under `BEGIN IMMEDIATE`, ordered validation requires every claimed position to exist as Deleting and every unclaimed position to be absent; only then does one timestamp feed ordinary INSERTs for expanded positions not in the claimed HashSet.
  before_after_ownership: Validation remains M ordered SELECTs. Before writing uses U ordinary INSERT executions with three binds, where U counts unclaimed positions in expanded input. After uses `ceil(U/100)` ordinary multi-row INSERT executions with at most 300 binds, in the same transaction and timestamp.
  implementation_shape: Preserve the claimed HashSet, subset gate, transaction and every validation query. Build owned unclaimed IDs directly from `expanded.iter().filter(...)` in original order without deduplication, then issue 100-row ordinary INSERT chunks.
  invariants: Claimed duplicates remain HashSet-deduped; expanded claimed duplicates validate repeatedly but do not write; expanded unclaimed duplicates remain a PK error with full rollback. Missing/non-Deleting claimed and existing unclaimed conflicts, same/overlap concurrent first winner, caller cleanup/error mapping and one timestamp remain exact.
  implementation: One file. The owner added a private 100-row extension chunk bound, derived owned unclaimed IDs directly from expanded order through the existing claimed HashSet, and emitted ordinary multi-row INSERTs with at most 300 binds in the unchanged immediate transaction and timestamp.
  independent_review: Fixed reviewer passed the initial implementation, the named-lifetime test fix and final churn cleanup. No blocking or non-blocking finding remains; validation, lock, projection, duplicate and concurrency semantics were confirmed unchanged.
  next_action: Low-risk state write batching is merged and canonical-validated; include canonical merge `b96a3ba76` in the next complete Runtime Capsule.
  validation: After an initial E0716 compile failure from temporary `&[claimed_id]` values crossing `tokio::join!`, the owner introduced named `claimed_set` values and passed four focused extension tests plus `cargo check -p state`, targeted rustfmt and diff check. Canonical main reran all four tests and state check successfully, restored Cargo.lock ordering noise and passed diff check. Coverage proves all subset/conflict states, claimed and unclaimed duplicates, 101 rows/timestamp, second-chunk rollback and same/overlap two-runtime winner behavior.
  delivery: `pending_capsule_delivery` from canonical merge `b96a3ba76`; current installed release remains `sha256:073ca9a6eb13c0b276425e8524fb4e20759f0a95593b07f8b322c64e85a37da7` from source `aae168a059e81df32985497572b4571bf811a2ee`.
  commit: owner `f1f4d5872560179a47f119ec9866b941118b1a4c`; canonical merge `b96a3ba76`

- id: code-health-134-agent-deletion-admission-insert-batching-audit
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-134-agent-deletion-admission-insert-batching-audit
  task_type: bounded_read_only_concurrent_state_write_audit
  depends_on: canonical main `f1c12e2e1`; follows code-health-132 audit but owns only admission's post-validation INSERT loop
  files: `codex-rs/state/src/runtime/threads.rs::begin_agent_subtree_deletion`, direct callers and focused admission/concurrency tests only
  base_commit: f1c12e2e1
  status: canonical_merged_pending_capsule_delivery
  objective: Determine whether the already-validated N ordinary admission INSERTs can be conservatively chunked without changing BEGIN IMMEDIATE first-winner semantics, all-absent gate, duplicate-input failure or rollback.
  constraints: Read-only audit first; no change to per-ID validation SELECTs, transaction mode, admission result enum, state schema, extend/set/delete/clear paths or actual deletion.
  go_gate: Prove concurrent winner behavior, duplicate input failure, existing Deleting/Blocked/Deleted outcomes, empty input, global timestamp, bind limits and later-chunk rollback with focused tests. Otherwise return NO-GO.
  audit_decision: GO. Non-empty admission acquires `BEGIN IMMEDIATE` before ordered per-ID validation. All Deleted returns AlreadyDeleted, any other existing row returns Conflict, and only an all-absent snapshot reaches ordinary Deleting INSERTs. Chunking after that gate cannot change lock acquisition, validation or the serialized first winner.
  before_after_ownership: Before: N ordinary INSERT executions with three binds after N unchanged validation SELECTs. After: `ceil(N/100)` ordinary multi-row INSERT executions with at most 300 binds, still after the same validation and inside the same immediate transaction and one timestamp.
  implementation_shape: Preserve empty error, transaction mode and every validation query/order. Prebuild owned ID strings only after the all-absent gate, then issue 100-row ordinary QueryBuilder INSERT chunks with no conflict clause.
  invariants: Same/overlap-set concurrent runtimes yield one Started winner and a Conflict loser; duplicate input remains an SQL error with zero rows even across chunks; all Deleted/Deleting/Blocked results, one timestamp, caller mappings and rollback remain exact.
  implementation: One file. The owner added a private 100-row admission chunk bound, prebuilt owned IDs only after all validation passed, and emitted ordinary QueryBuilder multi-row INSERTs with at most 300 binds under the unchanged immediate transaction and timestamp.
  independent_review: Fixed reviewer returned final Pass with no blocking or non-blocking finding, confirming lock/validation preservation, SQL/bind order and lifetimes, duplicate/trigger rollback and the two-runtime concurrency evidence.
  next_action: Low-risk state write batching is merged and canonical-validated; include canonical merge `855e7d1cb` in the next complete Runtime Capsule.
  validation: Owner passed four focused admission tests and `cargo check -p state`; targeted rustfmt and diff check passed. Canonical main reran all four tests and state check successfully, restored Cargo.lock ordering noise and passed diff check. Coverage proves empty error, single/multi Started, all Deleted AlreadyDeleted, Deleting/Blocked Conflict, same- and cross-chunk duplicate errors with zero rows, 101 rows with one timestamp, second-chunk trigger rollback, and unique Started/Conflict outcomes for two-runtime same-set and overlap-set races with no loser-only residue.
  delivery: `pending_capsule_delivery` from canonical merge `855e7d1cb`; current installed release remains `sha256:073ca9a6eb13c0b276425e8524fb4e20759f0a95593b07f8b322c64e85a37da7` from source `aae168a059e81df32985497572b4571bf811a2ee`.
  commit: owner `c71afb977ecfcb34b36ac4e53048515132734b3e`; canonical merge `855e7d1cb`

- id: code-health-133-phase2-selection-mark-batching-audit
  owner: /self/owner_main
  reviewer: /self/owner_main/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: main
  task_type: bounded_read_only_state_write_batching_audit
  depends_on: canonical main `10dd89645`; independent of code-health-132 file/state owner
  files: `codex-rs/state/src/runtime/memories.rs::mark_global_phase2_job_succeeded`, direct callers and focused phase2 selection tests only
  base_commit: 10dd89645
  status: canonical_committed_pending_capsule_delivery
  objective: Determine whether the post-clear N serial stage1 selection-mark UPDATEs can be replaced by one or conservatively chunked set-based update while preserving snapshot-match, missing/stale output, duplicate input, ownership and rollback semantics.
  constraints: Read-only audit first; no schema/index/API/job-state change, no altered clear-all baseline, no marking a newer snapshot by thread ID alone and no weakening of owned-running job CAS.
  go_gate: Prove exact `(thread_id, source_updated_at)` match semantics, duplicate and missing rows, selection timestamp values, bind limits, transaction rollback and public bool contract; quantify before/after statements with focused tests. Otherwise return NO-GO.
  audit_decision: GO. `stage1_outputs.thread_id` is the primary key, while selection must also match the input snapshot's `source_updated_at`. Rows-affected is ignored, so missing/stale inputs remain silent and duplicates are idempotent. The owned-running job CAS, clear-all baseline and marking loop already share one transaction.
  before_after_ownership: Before: one job CAS + one clear + N three-bind UPDATE executions. After: the same CAS and clear + `ceil(N/400)` VALUES-CTE UPDATE executions with 800 binds per full chunk, all in the original transaction.
  implementation_shape: Use a file-private 400-row chunk bound. Each CTE carries `(thread_id, source_updated_at)` and the UPDATE must require both fields through EXISTS while setting the marker timestamp only from a matching input row. Do not match on thread ID alone or alter the CAS/clear helpers.
  invariants: CAS false still commits and returns false without clearing; empty success only clears; missing/stale inputs remain unmarked; duplicate and multiple timestamps for one thread cannot mark a newer/current snapshot incorrectly; any chunk error rolls back job completion, clear and prior marks.
  implementation: Two files, +308/-10. The owner added a private 400-row chunk bound and VALUES-CTE UPDATEs with 800 binds per full chunk. Both EXISTS and marker-source subquery match thread ID plus source timestamp; CAS helper, clear, transaction, commit, bool and watermark logic remain unchanged.
  independent_review: Fixed reviewer completed full review, rustfmt delta review and two test-fix reviews. Final Pass confirmed explicit imports and comparing the real pre-failure `Some(0)` watermark baseline strengthen the rollback proof without changing production scope.
  next_action: Low-risk state write batching is canonical committed and combined-validated; include `368b5a8fa` in the next complete Runtime Capsule.
  validation: Owner passed all 20 focused phase2-selection tests, `cargo check -p state`, targeted rustfmt and diff checks. Canonical main reran all 20 tests and state check successfully after code-health-132 merged. Coverage includes 401 exact rows, duplicate across chunks, missing/stale inputs with a newer stored snapshot, precise clear/re-mark timestamps and a second-chunk trigger proving job CAS, prior clear and first-chunk marks all roll back. The first test run exposed missing explicit imports; a later 19/20 run exposed an incorrect hardcoded NULL watermark assertion, which was corrected to compare the real `Some(0)` pre-state before the final 20/20 pass.
  delivery: `pending_capsule_delivery` from canonical commit `368b5a8fa`; current installed release remains `sha256:073ca9a6eb13c0b276425e8524fb4e20759f0a95593b07f8b322c64e85a37da7` from source `aae168a059e81df32985497572b4571bf811a2ee`.
  commit: canonical `368b5a8fa`

- id: code-health-132-agent-deletion-state-write-batching-audit
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-132-agent-deletion-state-write-batching-audit
  task_type: bounded_read_only_state_machine_write_audit
  depends_on: canonical main `588dbfff6`; same file as code-health-130 but a distinct deletion-state hotspot
  files: `codex-rs/state/src/runtime/threads.rs` agent-deletion admission/state writers, direct callers and focused deletion tests only
  base_commit: 588dbfff6
  status: canonical_merged_pending_capsule_delivery
  objective: Determine whether repeated per-thread `agent_deletion_states` INSERT/upsert statements can be safely narrowed to conservative multi-row writes without changing subtree admission, claimed-vs-expanded handling, partial durability, timestamps or concurrent deletion ownership.
  constraints: Read-only audit first; no schema/index/API/state-machine change, no batching of thread/edge DELETEs by assumption, no weakened conflict/update predicate and no changed partial-error boundary.
  go_gate: Map every relevant loop separately, transaction boundaries, conflict clauses, claimed/expanded subsets, ordering, rows-affected use, failure durability and concurrent admissions; identify one smallest safe owner with before/after statements and focused tests. Otherwise return NO-GO.
  audit_decision: Bounded GO only for `set_agent_subtree_deletion_state`. Its loop uses one deferred transaction, one call-level timestamp, an unconditional targeted upsert and no rows-affected decision; repeated IDs write identical state/timestamp. Admission first-winner, expanded/unclaimed validation, delete/tombstone ordering and clear DELETE loops remain explicitly unchanged.
  before_after_ownership: Selected owner before is N targeted-upsert executions with three binds each. After is `ceil(N/100)` equivalent multi-row targeted-upsert executions with at most 300 binds, the same transaction and timestamp. Other per-thread loops retain their current statement ownership.
  implementation_shape: Prebuild owned thread-id strings for builder lifetimes, then use a file-private 100-row chunk bound and exact `ON CONFLICT(thread_id) DO UPDATE SET state=excluded.state, updated_at_ms=excluded.updated_at_ms`. Do not touch admission, extend, tombstone, thread/edge DELETE or clear paths.
  invariants: Empty/single/multi results, existing-row update, repeated IDs, caller-visible state and one timestamp per call remain unchanged; any later-chunk error restores the prior complete set. Admission winner, claimed/expanded filtering and deletion ordering are outside and remain byte-for-byte unchanged.
  no_change_evidence: `begin_agent_subtree_deletion` and `extend_agent_subtree_deletion` are semantically batchable only with stronger concurrency/duplicate matrices, while `delete_thread_subtree` shares actual delete ordering and `clear_agent_subtree_deletion` is a DELETE loop. They are not part of this tranche.
  implementation: One file, +136/-9. The owner added a private 100-row chunk bound, prebuilt owned IDs and emitted exact targeted multi-row upserts with at most 300 binds in the original transaction and timestamp scope. Admission, extend, tombstone/delete and clear paths are unchanged.
  independent_review: Fixed reviewer returned final Pass with no blocking or non-blocking finding and confirmed SQL/bind order and lifetimes, duplicate equivalence, timestamp ownership and second-chunk rollback coverage.
  next_action: Low-risk state write batching is merged and combined-validated; include canonical merge `9d95a6955` in the next complete Runtime Capsule.
  validation: Owner passed two focused state-setter tests and `cargo check -p state`; targeted rustfmt and diff check passed. Canonical main reran both focused tests and state check successfully alongside code-health-133, restored Cargo.lock ordering noise and passed diff check. Coverage proves empty, single/multi, Deleting-to-Blocked-to-Deleted updates, duplicate IDs, 101 rows, one timestamp per call and a test-local second-chunk trigger rolling all 101 rows back to their prior Deleting state.
  delivery: `pending_capsule_delivery` from canonical merge `9d95a6955`; current installed release remains `sha256:073ca9a6eb13c0b276425e8524fb4e20759f0a95593b07f8b322c64e85a37da7` from source `aae168a059e81df32985497572b4571bf811a2ee`.
  commit: owner `9bdd2bdfbe9c966da8a26f2d2697b729a0442633`; canonical merge `9d95a6955`

- id: code-health-131-agent-job-items-batch-insert-audit
  owner: /self/owner_main
  reviewer: /self/owner_main/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: main
  task_type: bounded_read_only_state_write_batching_audit
  depends_on: canonical main `4c7472dd6`; independent of code-health-130 file and contract
  files: `codex-rs/state/src/runtime/agent_jobs.rs::create_agent_job`, direct callers and focused agent-job state tests only
  base_commit: 4c7472dd6
  status: canonical_committed_pending_capsule_delivery
  objective: Determine whether agent-job creation's one parent INSERT plus N serial item INSERT statements can use conservative QueryBuilder chunked multi-row item inserts without changing atomic creation, item order/identity, duplicate/error or empty-job behavior.
  constraints: Read-only audit first; no schema/index/API/status-machine change, no ID generation change, no silent conflict handling and no job execution/cancellation rewrite.
  go_gate: Prove parent-plus-items transaction ownership, item key/order and bind limits, empty input contract, duplicate identifiers, later-chunk rollback and exact returned job semantics; quantify before/after statements and focused tests. Otherwise return NO-GO.
  audit_decision: GO. Creation already owns one transaction containing the parent INSERT and all ordinary item INSERTs. Item identity is `(job_id, item_id)` with a parent FK; there is no row-index/source unique constraint. Empty input validly creates only the parent, while duplicate item identity must remain a propagated constraint error.
  before_after_ownership: Before: one parent INSERT plus N item INSERT executions/awaits with eight binds per item, then commit and `get_agent_job` readback. After: the same parent statement plus `ceil(N/chunk)` item INSERT executions in the same transaction, with commit/readback unchanged.
  implementation_shape: Add only a file-private conservative chunk bound and QueryBuilder multi-row ordinary INSERT in `agent_jobs.rs`. Keep JSON serialization in the transaction and in input/chunk order; do not add conflict handling or alter ID generation.
  invariants: Parent and every item remain atomically created; empty jobs remain valid; item IDs/content/status/order facts and returned job are equivalent; duplicate/constraint errors propagate; any later-chunk failure leaves neither parent nor partial items.
  implementation: One file, +206/-15. The owner added a private 64-row chunk bound and ordinary QueryBuilder multi-row INSERTs with 512 binds per full chunk while retaining transaction acquisition, parent INSERT, commit and post-commit readback. JSON remains serialized in transaction and input/chunk order.
  independent_review: Fixed reviewer completed the initial review and a targeted-rustfmt delta review; both final Pass with no blocking finding and no added test gap.
  next_action: Low-risk state write batching is canonical committed and combined-validated; include `08479c302` in the next complete Runtime Capsule.
  validation: Owner passed six focused `runtime::agent_jobs::tests`, `cargo check -p state`, targeted rustfmt and diff checks. Canonical main reran all six tests and state check successfully after code-health-130 merged. Coverage includes empty/single/multi creation, returned job/progress fields, 65 rows across two chunks, same-chunk duplicate atomic failure and a duplicate at the first row of chunk two proving parent plus prior items roll back.
  delivery: `pending_capsule_delivery` from canonical commit `08479c302`; current installed release remains `sha256:073ca9a6eb13c0b276425e8524fb4e20759f0a95593b07f8b322c64e85a37da7` from source `aae168a059e81df32985497572b4571bf811a2ee`.
  commit: canonical `08479c302`

- id: code-health-130-thread-skills-batch-insert-audit
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-130-thread-skills-batch-insert-audit
  task_type: bounded_read_only_state_write_batching_audit
  depends_on: canonical main `cfb662234`; semantically adjacent to code-health-129 but independently proved replace-all behavior
  files: `codex-rs/state/src/runtime/threads.rs::persist_thread_skills`, direct callers and focused persistence tests only
  base_commit: cfb662234
  status: canonical_merged_pending_capsule_delivery
  objective: Determine whether the DELETE plus N serial thread-skill INSERT statements in one transaction can be replaced by conservative QueryBuilder chunked multi-row inserts while preserving replace-all, order, duplicate/error and rollback semantics.
  constraints: Read-only audit first; no schema/index/API change, no skill lifecycle rewrite, no weakening of DELETE-plus-insert atomicity, no silent duplicate handling and no mechanical assumption that code-health-129 semantics apply.
  go_gate: Map exact keys/order/error behavior, bind limits, empty replacement, duplicate inputs and rollback after DELETE or a later chunk failure; quantify N statements to bounded chunks and identify focused tests. Otherwise return NO-GO.
  audit_decision: GO. `thread_skills` is replace-all state keyed only by `(thread_id, position)`; duplicate content is legal and position defines read order. The existing single transaction performs DELETE then globally enumerated ordinary INSERTs, so chunking the same ordinary INSERTs preserves constraint errors and SQLite writer serialization while any error rolls back the DELETE and prior chunks.
  before_after_ownership: Before: begin + one DELETE with one bind + N INSERT executions with five binds each + commit. After: pre-serialize each kind with its original global position, then begin + the same DELETE + `ceil(N/100)` multi-row INSERT executions with at most 500 binds each + commit. None and empty still commit the DELETE and therefore clear the set.
  implementation_shape: Keep the DELETE and shared transaction, pre-serialize kinds before opening it, and use a file-private 100-row QueryBuilder chunk bound with ordinary INSERT and no conflict clause. Retain global positions, column/bind order and existing caller Result/warn mapping.
  invariants: Replacement is atomic; order and all fields roundtrip; duplicate content remains legal; any constraint failure remains an error and restores the prior complete set; concurrent writers can only leave one complete replacement, never a mixed set.
  implementation: One file, +167/-21. The owner added a private 100-row chunk bound, pre-serialized every kind before the transaction, preserved DELETE and global positions, and emitted ordinary QueryBuilder multi-row inserts with at most 500 binds per chunk.
  independent_review: Fixed reviewer found one P2 in round one: an unused `let Some(skills)` binding remained after DELETE. The owner removed it and unified None/empty through DELETE plus zero chunks plus commit. Round two final Pass reported no remaining findings.
  next_action: Low-risk state write batching is merged and combined-validated; include canonical merge `cdee3db3c` in the next complete Runtime Capsule.
  validation: Owner passed two focused `persist_thread_skills` tests and `cargo check -p state`; targeted rustfmt and diff check passed. Canonical main reran both focused tests and state check successfully alongside code-health-131, restored Cargo.lock ordering noise and passed diff check. Coverage proves None/empty clear, ordered replacement, duplicate content, all three skill kinds, 101 rows across two chunks, and a test-local second-chunk trigger failure restoring the complete prior set.
  delivery: `pending_capsule_delivery` from canonical merge `cdee3db3c`; current installed release remains `sha256:073ca9a6eb13c0b276425e8524fb4e20759f0a95593b07f8b322c64e85a37da7` from source `aae168a059e81df32985497572b4571bf811a2ee`.
  commit: owner `e3cccb627b60ea51957e70d490f5b8a04d6b75df`; canonical merge `cdee3db3c`

- id: code-health-129-dynamic-tools-batch-insert-audit
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: perf/code-health-129-dynamic-tools-batch-insert-audit
  task_type: bounded_read_only_state_write_batching_audit
  depends_on: canonical current main; independent of code-health-127 and claim state machine
  files: `codex-rs/state/src/runtime/threads.rs::persist_dynamic_tools`, direct callers and focused persistence tests only
  base_commit: aae168a059e81df32985497572b4571bf811a2ee
  status: canonical_merged_pending_capsule_delivery
  objective: Determine whether N serial dynamic-tool INSERT…ON CONFLICT DO NOTHING statements in one transaction can be replaced by QueryBuilder chunked multi-row inserts while preserving first-write/position/partial-existing/error semantics.
  constraints: Read-only audit first; no schema/index/API change, no replacement semantics, no tool reordering, no weakened JSON serialization errors and no dynamic-tool lifecycle rewrite.
  go_gate: Prove multi-row conflict behavior for empty/full/partial-existing positions, bind limits and transaction rollback; quantify N statements to bounded chunks and provide focused tests. Otherwise return NO-GO.
  audit_decision: GO. Dynamic tools are immutable first-write data keyed by `(thread_id, position)`. The current single transaction holds SQLite writer ownership across all N inserts, so chunked multi-row inserts in the same transaction preserve concurrent first-writer behavior, per-position partial-existing conflict handling and rollback.
  before_after_ownership: Before: begin + N INSERT executions/awaits + commit with 7N binds. After: pre-serialize the same schemas, then begin + `ceil(N/100)` QueryBuilder multi-row INSERT executions + commit with the same 7N binds. A 100-row chunk uses 700 variables and stays below the traditional 999 limit.
  implementation_shape: In `threads.rs`, keep None/empty early returns and original global position numbering; pre-serialize schema strings, then use a file-private 100-row chunk constant and QueryBuilder `push_values` with targeted `ON CONFLICT(thread_id, position) DO NOTHING`. All chunks share one transaction. Do not use `INSERT OR IGNORE`, replace/update, pre-selects or chunk-local positions.
  invariants: Full/partial existing positions retain first-written content; missing positions insert; get order remains position ascending; namespace/defer/schema roundtrip is unchanged; serialization or any chunk SQL error leaves zero newly committed rows; concurrent writers cannot produce a mixed committed set under the existing transaction-level writer lock.
  implementation: One file, +134/-17. The owner added a private 100-row chunk bound, pre-serialized every schema before opening the transaction, retained global positions, and executed each QueryBuilder multi-row insert with 700 binds inside the original shared transaction and targeted position conflict clause.
  independent_review: Fixed reviewer passed the implementation in the first round with no findings. Review confirmed bind order/lifetimes, first-write and partial-existing behavior, global ordering, None/empty handling and the 101-tool chunk boundary.
  next_action: Low-risk state write batching is merged; include canonical merge `22f440c74` in the next complete Runtime Capsule.
  validation: Owner passed two focused `persist_dynamic_tools` tests, `cargo check -p state`, rustfmt and diff check. Canonical main reran the two focused tests and `cargo check -p state` successfully, then restored Cargo.lock ordering noise and passed diff check. Focused coverage includes None/empty, first-write plus partial-existing positions, namespace Some/None, defer values, nested schema roundtrip and 101 tools across two chunks. No injected second-chunk rollback test; the unchanged single-transaction structure provides the rollback boundary and reviewer judged this non-blocking.
  delivery: `pending_capsule_delivery` from canonical merge `22f440c74`; current installed release remains `sha256:073ca9a6eb13c0b276425e8524fb4e20759f0a95593b07f8b322c64e85a37da7` from source `aae168a059e81df32985497572b4571bf811a2ee`.
  commit: owner `da6a83886c7dcdd542bb21f0f41a0ad0dcfc4d70`; canonical merge `22f440c74`

- id: code-health-128-memory-startup-claim-batching-audit
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: pending owner audit branch
  task_type: bounded_read_only_state_claim_write_audit
  depends_on: code-health-127 canonical merged; independent of its usage-update method
  files: `codex-rs/state/src/runtime/memories.rs::claim_stage1_jobs_for_startup`, `try_claim_stage1_job` and direct claim tests/callers only
  base_commit: pending sync to current canonical
  status: no_go_complete
  objective: Determine whether startup memory claim selection performs one claim transaction/query per scanned thread and whether selection plus claims can be narrowed or batched without weakening lease, concurrency-cap or first-winner semantics.
  constraints: Read-only audit first; no schema/index/state-machine change, no overclaim beyond max_claimed/max_running_jobs, no weakened compare-and-set/lease ownership, no changed ordering/filtering and no broad memory pipeline rewrite.
  go_gate: Map selection and per-candidate claim SQL/transactions, concurrent claimant races and return ordering; quantify scan_limit/max_claimed queries before/after; identify a single SQL or existing transaction boundary that preserves atomic claim semantics and focused tests. Otherwise return NO-GO.
  audit_decision: NO-GO. Each candidate claim's independent BEGIN IMMEDIATE/commit is part of the concurrent lease contract: it lets workers interleave at candidate boundaries, serializes global running-cap checks and preserves first-winner/token ownership. Candidate k failure rolls back only k while earlier successful claims remain durable.
  before_after_ownership: Current cost is one selection query plus C independent claim transactions with 1–4 statements each. A shared transaction saves begin/commit pairs but monopolizes the writer lock, changes worker fairness/slot allocation and changes partial-error durability. A single statement would duplicate the full watermark/lease/retry/backoff/running-cap state machine and cannot prove updated-desc processing/RETURNING order. Exact chunk size preserving semantics is therefore one.
  evidence: Selection returns up to 5000 ordered candidates; default max_claimed is two but unreachable/backoff candidates can force many attempts. Existing two-runtime tests prove same-thread first winner and different-thread global cap under SQLite single-writer serialization.
  next_action: Pause batching. A future optimization may conservatively reduce C through measured selection prefiltering while retaining per-candidate CAS transactions, but must not duplicate claim eligibility rules without a shared owner.
  validation: Read-only selection/claim/state-machine/concurrency audit; no product change or tests.
  commit: none

- id: code-health-127-memory-usage-batch-update-audit
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: pending owner audit branch
  task_type: bounded_read_only_state_write_batching_audit
  depends_on: canonical current main; independent of recent thread/subscription paths
  files: `codex-rs/state/src/runtime/memories.rs::record_stage1_output_usage`, direct state-api bridge/callers and focused usage/ranking tests only
  base_commit: pending sync to current canonical
  status: canonical_merged_installed_effective
  objective: Determine whether N serial UPDATE statements inside one transaction can be replaced by one existing QueryBuilder/CTE update while preserving duplicate-ID increment multiplicity, missing-row behavior, shared timestamp and rows-affected contract.
  constraints: Read-only audit first; no schema/index/cache/state, no change to citation detection or ranking semantics, no dedup that loses multiplicity, no SQL business-schema duplication and no broad memory-pipeline rewrite.
  go_gate: Prove SQLite/SQLx-supported one-statement shape for empty/single/duplicate/missing IDs and parameter limits; quantify statements/round trips before/after; preserve exact updated-row return semantics and transaction/error atomicity with focused tests. Otherwise return NO-GO.
  audit_decision: GO. Production citation parsing normally deduplicates IDs, but the state API and existing tests intentionally preserve duplicate multiplicity. The current method executes N UPDATE statements in one transaction. Existing state code already uses SQLx QueryBuilder and SQLite RETURNING, so distinct IDs can be aggregated in Rust and updated in conservative 400-ID chunks without new schema/API.
  before_after_ownership: Before: begin + N UPDATE executions/awaits + commit, 2N binds, with each existing occurrence contributing one to usage and the returned count. After: aggregate D distinct IDs with multiplicities, then begin + `ceil(D/400)` CTE UPDATE…RETURNING executions + commit, 2D+Q timestamp binds. Each returned existing ID contributes its original multiplicity in Rust, preserving `Σ m(x)` while missing IDs contribute zero.
  implementation_shape: In `memories.rs`, add a local 400-distinct-ID chunk constant, aggregate to owned ID/count pairs, and build `WITH input(thread_id, increment) AS (VALUES...) UPDATE stage1_outputs ... RETURNING thread_id` using QueryBuilder. Use one timestamp and one transaction across all chunks. Do not use `rows_affected()` for the public return value. Extend focused usage/ranking tests for empty, missing, duplicates, NULL usage and the 400/401 boundary; add rollback coverage only with existing test-local SQLite mechanisms, not a production hook.
  invariants: Duplicate IDs increment and count once per occurrence; missing rows are ignored; NULL usage starts at zero; every updated row receives the same timestamp; any chunk failure rolls back earlier chunks; no citation parser, ranking, state API, schema or index change.
  implementation: Two files, +143/-12. A BTreeMap aggregates stable owned ID/count pairs; each 400-entry chunk builds one 801-bind-or-fewer VALUES CTE UPDATE…RETURNING inside a shared transaction and timestamp. Returned existing IDs are binary-searched in the sorted chunk and contribute their original multiplicity. No API/schema/caller change.
  independent_review: Fixed reviewer found only trailing whitespace in round one; the owner removed it and added an explicit cross-chunk equal-timestamp assertion. Final Pass confirmed SQL/bind order and lifetimes, multiplicity, missing/NULL behavior, chunk boundary and transaction rollback structure.
  next_action: Complete; merged and installed effective.
  validation: Owner passed three focused record-stage1-usage tests and state check, targeted package rustfmt and diff check. Canonical main reran all three focused tests and state check successfully. Cargo.lock and unrelated runtime import-order noise were restored.
  delivery: `canonical_merged_installed_effective` in schema-v2/293-entry Runtime Capsule `sha256:073ca9a6eb13c0b276425e8524fb4e20759f0a95593b07f8b322c64e85a37da7` from canonical source `aae168a059e81df32985497572b4571bf811a2ee`. Deep strict codesign passed with ad-hoc identifier `com.openai.root-worker-prototype.runtime.dev`. Exact restart request `call_3cc4d400eea6482ba58d750ea8154a90`, activation `5840b1cb-196e-4cca-9c90-ba515991bf19`, source/new launch `32758-1792869551235` -> `32758-1792870665938`, commit/current control revision `340898` / `340915`, payload PID/PGID `17670`, app-server descendant PID `17822`; prepare was `prepared`/sealed and authoritative outcome `completed`/`committed_active`. Selected, committed, external-current and active launch all identify the new release; external-previous is `sha256:b980df7001fa52197cfc15ff7bbae4ad490b75044719b6baaf49a41b36666784`; pending selection and last failure are null.
  commit: owner `c58ca1e627d14c23ffafaa0b620cfb3be3d16b92`; canonical merge `6690a9feb`

- id: code-health-126-outgoing-connection-fanout-audit
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: pending owner audit branch
  task_type: bounded_read_only_outgoing_queue_fanout_audit
  depends_on: canonical current main; independent of thread-store/subscription audits
  files: `codex-rs/app-server/src/outgoing_message.rs` multi-connection send loops, channel ownership and focused tests only
  base_commit: pending sync to current canonical
  status: no_go_complete
  objective: Determine whether repeated serial `sender.send(...).await` loops for connection fan-out duplicate enqueue/backpressure ownership and can be consolidated or narrowed using an existing ordered bounded-channel primitive without changing per-connection delivery/order/error semantics.
  constraints: Read-only audit first; no unbounded task fan-out, no channel capacity change, no dropped messages, no cross-message/per-connection reorder, no protocol change and no generic messaging framework.
  go_gate: Map all fan-out loops and call frequency, channel capacity/consumer ordering and failure behavior; quantify N sends/awaits/clones before/after; identify one existing helper or reservation primitive that preserves bounded backpressure and deterministic order with a focused regression matrix. Otherwise return NO-GO.
  audit_decision: NO-GO. The three loops have distinct contracts: request fan-out stops on the first send error with one warning and pending cleanup; notification fan-out continues with per-item warnings; replay sends different requests in sorted order and continues. Empty-target semantics also differ because one notification entrypoint maps an empty slice to Broadcast.
  before_after_ownership: Current loops use N bounded-channel sends/awaits/envelopes and preserve slot-level fairness and partial prefixes. `reserve_many(N)` reduces awaits only for N≤128 but atomically reserves the batch, changes concurrent-producer interleaving and close-time partial delivery, and fails above channel capacity. Chunking retains those semantic changes; per-item permits retain N awaits.
  evidence: The channel is bounded at 128 with a single FIFO router consumer. Tokio reservations share a fairness queue; batch reservation changes head-of-line behavior. Existing single-send write-complete ownership is separate and cannot be merged. A generic helper would encode incompatible error policies without removing clones, awaits or envelopes.
  next_action: Pause this region. Revisit only if product contracts explicitly permit changed global interleaving/partial failure and a chunked reservation design is justified; do not abstract the loops merely for line-count reduction.
  validation: Read-only loop/channel/consumer/Tokio primitive audit; no product change or tests.
  commit: none

- id: code-health-125-resume-state-metadata-reread-audit
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: pending owner audit branch
  task_type: bounded_read_only_resume_metadata_projection_audit
  depends_on: installed-effective code-health-118/121/122; independent of paused code-health-123/124
  files: `app-server` persisted native thread resume loader, `thread-store::read_thread(include_history=true)` output projection, and direct state metadata callers/tests only
  base_commit: pending sync to current canonical
  status: no_go_complete
  objective: Determine whether persisted resume performs a second state-DB `get_thread` after `thread_store.read_thread(include_history=true)` has already loaded and overlaid the same authoritative metadata, and whether one projection owner can be removed or narrowed.
  constraints: Read-only audit first; preserve agent path/role/root identity, config cwd/provider/environment, archive/history and DB-unavailable semantics; no StoredThread catch-all DTO growth, schema/cache/state or unrelated resume rewrite.
  go_gate: Map exact reads and field provenance for cold/live/already-loaded and DB-unavailable paths; prove which state fields are duplicated versus missing from StoredThread; quantify per-resume point reads and identify a minimal existing projection boundary with a complete regression matrix. Otherwise return NO-GO.
  audit_decision: NO-GO. Local include-history resume currently performs two full thread metadata reads, but the later app-server read is the only owner of DB-only atomic `run_config`, raw approval/sandbox merge semantics and a newer t2 snapshot used by already-loaded metadata repair. StoredThread carries many overlapping fields but not all equivalent resume facts.
  before_after_ownership: State-backed ID or explicit-path resume currently performs two metadata point reads plus one full rollout snapshot parse; an ideal projection could reduce this to one row and one parse. Direct deletion would lose run-config fallback and change cwd/path/role/root/config timing. A narrow replacement requires a new resume DTO/API and an explicit snapshot contract, while only saving one small point-row decode without measurement.
  evidence: Field provenance was mapped across state-backed, state-missing/error, DB-absent, rollout-only, explicit path, archived, already-loaded and root/subagent cases. The later read's error remains intentionally ignored; state-vs-rollout conflict and raw policy parsing differ from StoredThread's typed/defaulted projection.
  next_action: Pause this region. Revisit only if a store-owned typed resume projection already exists for another requirement and can atomically return StoredThread plus run-config/raw policy facts; do not widen public StoredThread or add a one-off DTO for this optimization.
  validation: Read-only call-chain and field-provenance audit; no product change or tests.
  commit: none

- id: code-health-124-subscription-resume-task-fanout-audit
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: pending owner audit branch
  task_type: bounded_read_only_lifecycle_task_fanout_audit
  depends_on: code-health-122 merged pending delivery; independent of canonical Capsule production
  files: file-subscription lifecycle contributor resume hook, `restore_thread_subscriptions` and direct registry/tracker/runtime calls/tests only
  base_commit: pending sync to current canonical
  status: no_go_complete
  objective: Determine whether one detached subscription-restore task per resumed thread creates an unbounded startup fan-out and whether ownership can be narrowed to an existing bounded lifecycle worker or semaphore without changing resume latency, registration semantics or failure isolation.
  constraints: Read-only audit first; no readiness barrier, no change to code-health-122 loader bound, no global executor/state machine, no dropped restore attempts, no cross-thread ordering promise, and no schema/protocol changes.
  go_gate: Map the exact spawn owner, task lifetime and maximum fan-out; quantify per-thread/per-subscription work and shared resources; identify an existing bounded primitive whose ownership survives task lifetime and shutdown; prove error/cancellation/reload semantics and a deterministic regression matrix. Otherwise return NO-GO.
  audit_decision: NO-GO. Each successful materialization invokes a synchronous lifecycle hook once, but the subscription contributor spawns and detaches a restore task with no JoinHandle, TaskTracker, semaphore, queue, Drop or shutdown/drain owner. Code-health-122 bounds loader arrival to eight, not restore lifetime; slow detached restores can outlive permits and accumulate toward S.
  before_after_ownership: Current restore concurrency at time t is all detached tasks whose arrival has occurred and duration has not elapsed, with upper bound S and ΣP subscription registrations. A semaphore acquired inside each spawned task would bound active bodies but still create S unowned waiter tasks and preserve runtime-drop loss. A real Q-bound requires a contributor-owned queue/worker plus task observation and shutdown semantics, which is a new lifecycle subsystem rather than a narrow owner deletion.
  evidence: Resume emits the contributor hook only after true materialization; already-live and same-ID concurrent materialization paths avoid another hook. Restore and stop/cancel both detach tasks, have no ordering barrier, and can race into stop-after-restore resurrection. Existing app-server TaskTracker and thread-service semaphores do not cover extension lifecycle ownership.
  next_action: Pause this region. Any future work must be a separately designed extension lifecycle async-task owner with bounded admission, duplicate policy, panic observation, restore-vs-stop ordering and shutdown drain/cancel contract; do not ship a semaphore-only wrapper.
  validation: Read-only lifecycle/spawn/registry inspection; no product change or tests.
  commit: none

- id: code-health-123-subscription-state-boolean-projection-audit
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: pending owner audit branch
  task_type: bounded_read_only_state_projection_performance_audit
  depends_on: installed-effective code-health-121 contract; independent of code-health-122 `start.rs`
  files: `codex-rs/state/src/runtime/threads.rs::list_thread_subscription_states`, its state-api shape and focused SQL tests only
  base_commit: pending sync to current canonical
  status: no_go_complete
  objective: Determine whether the authoritative subscription-state enumeration can preserve strict invalid/non-array failure semantics while projecting only thread ID and active boolean in SQLite/Rust, rather than transferring and fully deserializing every subscription JSON payload.
  constraints: Read-only audit first; preserve code-health-121 empty-vs-missing authority, archived filter, updated-desc order and fail-closed semantics; no schema/index/cache/state, no change to ThreadStore or startup restoration, and no weakening of JSON validation.
  go_gate: Quantify rows and bytes/allocations/deserializations before/after; prove SQLite JSON functions and the Rust row decoder distinguish malformed, non-array, empty and nonempty snapshots with the same error boundary; identify one complete removable owner and focused tests. Otherwise return NO-GO.
  audit_decision: NO-GO. The current typed `Vec<PersistedSubscription>` parse is the only owner that validates not only JSON syntax and the outer array but every variant tag, required field, field type and nested schedule schema. SQLite JSON1 can preserve malformed/non-array rejection but cannot reject structurally valid `[{}]`, unknown variants or invalid nested payloads without duplicating the full business schema in SQL.
  before_after_ownership: An ideal SQL boolean projection would reduce A-row/J-byte DB transfer and Rust typed allocation to O(A), but it is not semantically equivalent. The only equivalent narrow change is borrowing the SQLx row string instead of allocating an owned String; it still transfers J bytes and performs A typed parses/O(J) allocations, so it removes no complete recurring owner and is insufficient for a tranche.
  evidence: Local SQLite 3.51 experiments covered malformed, object/null/scalar, empty/nonempty arrays, malformed elements and unknown variants; protocol subscription tests passed 4/4. JSON1 exposes structural functions only. Current state writers serialize typed values, while readers consistently retain fail-closed validation for corruption and future-incompatible data.
  next_action: Pause this region unless a future canonical DB-enforced/versioned subscription schema exists. Do not replace typed validation with outer-JSON-only SQL projection or add a custom SQL validator/serde visitor for this micro-optimization.
  validation: Read-only SQLite JSON1 experiments, source inspection and protocol subscription tests 4/4; no product change.
  commit: none

- id: code-health-122-startup-subscription-restore-fanout-audit
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: pending owner audit branch
  task_type: bounded_read_only_startup_restore_performance_audit
  depends_on: canonical `dce439165`; code-health-121 enumeration contract; independent of the canonical 119/120/121 Capsule build
  files: `codex-rs/app-server/src/request_processors/thread_processor/start.rs::restore_active_event_subscription_threads_on_startup_inner`, its direct loader/runtime calls and focused startup tests only
  base_commit: `dce439165`
  status: canonical_merged_installed_effective
  objective: Determine whether startup restoration of S active subscription threads serially owns independent per-thread loads and can use an existing bounded-concurrency pattern or narrower skip boundary without changing startup, failure or lifecycle semantics.
  constraints: Read-only audit first; no change to the code-health-121 enumeration/store contract, no unbounded fan-out, no startup completion redefinition, no swallowed failures beyond the existing warn-and-continue contract, no schema/cache/state, and no app-wide executor abstraction.
  go_gate: Prove exact caller frequency, per-ID call chain and shared-resource/ordering dependencies; quantify serial versus bounded-concurrent critical path and load count; identify an existing concurrency primitive/pattern and a deterministic regression matrix. Otherwise return NO-GO.
  audit_decision: GO. The sole caller spawns one unawaited background restore task during MessageProcessor construction, so it does not gate server readiness. Each ID performs independent persisted read/config/materialization/live metadata/watch-state work; shared state is protected by short global or per-ID critical sections, and cross-ID input order has no API contract or notification effect.
  before_after_ownership: For S active IDs with load durations Li, before critical path is `T_enum + ΣLi`. After a work-conserving bound B=8 it is `T_enum + C_B(L)`, with at most eight loader attempts and unchanged S total attempts. The outer restore function still consumes every result before completing; existing independently spawned subscription contributor tasks are unchanged.
  implementation_shape: Production only `start.rs`: add a local `STARTUP_SUBSCRIPTION_RESTORE_CONCURRENCY = 8` and use a file-private bounded attempt helper or direct stream pipeline with `buffer_unordered(8)`. Preserve exact per-ID info/warn handling, do not spawn per ID, and do not modify the loader, code-health-121 enumeration, runtime traits or readiness. Deterministic tests must prove max in-flight ≤8, all IDs attempted exactly once, one error does not short-circuit, and completion waits for the last attempt.
  invariants: Already-loaded IDs still run the full ensure path because it repairs persisted live metadata. List failure remains warn-and-return; per-ID failure remains warn-and-continue; cancellation still drops the outer bounded stream; no duplicate-ID dedup or per-key scheduler is added because production stores already return unique IDs.
  implementation: One production/test file, +138/-7. A file-private concurrency constant and bounded unordered consumer wrap exactly the per-ID ensure attempt; every completion retains its thread ID and original info/warn handling. No per-ID task is detached, the outer future consumes all results, and no loader, enumeration, readiness, trait or subscription-contributor code changed.
  independent_review: Fixed reviewer returned first-round Pass, confirming boundedness, wait-all, all-attempt/error continuation, unchanged logging semantics, no detached loader and deterministic semaphore coverage.
  next_action: Complete; merged and installed effective.
  validation: Owner passed the new bounded-concurrency test, existing startup restore integration test, app-server no-run compilation and debug build, targeted rustfmt and diff check. Canonical main reran the bounded-concurrency test, existing startup restore integration test and app-server debug build successfully.
  delivery: `canonical_merged_installed_effective` in schema-v2/293-entry Runtime Capsule `sha256:b980df7001fa52197cfc15ff7bbae4ad490b75044719b6baaf49a41b36666784` from canonical source `945834e7684cb09766b07b4ad0cbace79bcd4d85`. Deep strict codesign passed with ad-hoc identifier `com.openai.root-worker-prototype.runtime.dev`. Exact restart request `call_f0307b1a41384dee90f1d8c38d677110`, activation `c0e1dfd1-3763-4809-bb1d-a334716b7987`, source/new launch `32758-1792868749553` -> `32758-1792869551235`, commit/current control revision `340572` / `340586`, payload PID/PGID `13554`, app-server descendant PID `13650`; prepare was `prepared`/sealed and authoritative outcome `completed`/`committed_active`. Selected, committed, external-current and active launch all identify the new release; external-previous is `sha256:ea01b79e556c440272a144609d0ccb059b303fa9b98d183b916db87984940994`; pending selection and last failure are null.
  commit: owner `851bcd903220bf98cea27b0f1c278461ca374652`; canonical merge `1c5a78be5`

- id: code-health-121-active-file-subscription-enumeration-audit
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `perf/code-health-121-active-subscription-enumeration-audit`
  task_type: bounded_read_only_subscription_enumeration_performance_audit
  depends_on: canonical `354e8219e`; independent of pending-delivery code-health-119/120 and blocked code-health-71
  files: `codex-rs/thread-store/src/local/list_threads.rs::list_thread_ids_with_active_subscriptions`, the corresponding state-api/runtime and state SQL owners, directly connected subscription metadata tests, and the sole app-server start caller context
  base_commit: `354e8219e`
  status: canonical_merged_installed_effective
  objective: Determine whether active file-subscription enumeration unnecessarily performs a full thread listing plus per-row subscription point reads after the state DB has already provided active IDs, and identify at most one existing-boundary narrowing that preserves legacy rollout fallback.
  constraints: Read-only audit first; no schema/index/cache/state, no deletion of legacy fallback without proof, no change to active-only semantics, dedup/order, archived scope, state-DB unavailable/error behavior, or app-server startup/refresh behavior. Do not revisit code-health-119/120 listing owners.
  go_gate: Establish the production call frequency and lifecycle, the exact authority of the state DB active-ID query versus `get_thread_subscriptions` values (`Some(nonempty)`, `Some(empty)`, `None`), the rollout fallback population and archive scope, and quantified before/after work for T threads and S active IDs. A GO must remove or narrow a complete recurring owner using an existing boundary and include a bounded regression matrix; otherwise return NO-GO.
  audit_decision: GO. The sole production caller runs once per app-server/MessageProcessor startup. The state active-ID query currently returns only non-archived nonempty snapshots, after which thread-store lists all non-archived threads and performs a subscription point read for every row not already active. `Some(empty)` is authoritative cleared state and must suppress fallback, while row absence or `subscriptions IS NULL` permits legacy rollout fallback.
  before_after_ownership: Let T be eligible listed threads, S state-active rows, A all authoritative state snapshots including empty, and L state-missing/NULL candidates with rollout paths. Before: one active-ID query, K listing pages, T-S serial subscription point reads and L rollout loads. After: one authoritative state enumeration, K unchanged listing pages, zero subscription point reads and the same L rollout loads. DB-unavailable behavior remains listing plus rollout fallback.
  implementation_shape: Replace the state-level active-only ID query with one non-archived authoritative-subscription-state enumeration returning thread ID plus active flag; thread-store builds both ordered active output and an authoritative-known set, skips all known active/empty IDs during the existing full listing, deletes the per-row subscription read owner, and retains rollout fallback only for state-missing/NULL candidates. Public ThreadStore active-ID API and app-server caller remain unchanged.
  invariants: Preserve active-only output, current local ordering and dedup, non-archived scope, authoritative empty suppression, state-missing/NULL legacy discovery, DB unavailable/query and rollout-load error behavior, and the one-shot startup restore caller semantics. Do not add tie-breakers, DTO fields to ordinary listing, schema/index/cache/state or migration markers.
  regression_matrix: State active; state empty despite older active rollout; state missing/NULL with legacy active/empty/none; archived state/rollout; DB unavailable; enumeration query/malformed JSON failure; rollout load failure; mixed ordering/dedup; app-server restore list/per-ID failure behavior.
  implementation: Five specified files, +216/-38. The state runtime now strictly deserializes every non-null subscription snapshot into `Vec<PersistedSubscription>` and returns `(ThreadId, active)` rows; non-array or invalid JSON fails closed. Thread-store builds the authoritative-known set and ordered active output in one pass, skips known active/empty rows during the unchanged full non-archived listing, removes per-row subscription reads, and preserves rollout fallback for missing/NULL candidates.
  independent_review: Fixed reviewer required three rounds. The first review caught valid non-array JSON being misclassified as authoritative empty; the owner replaced length projection with strict typed deserialization. Later rounds closed a test ownership issue and removed Cargo.lock churn; final Pass.
  next_action: Complete; merged and installed effective.
  validation: Owner passed two focused state tests, six focused thread-store tests, state+thread-store no-run compilation, app-server debug build, targeted rustfmt and diff check. Canonical main reran both state subscription-state tests, three active-subscription listing matrix tests, and the app-server debug build successfully.
  delivery: `canonical_merged_installed_effective`; batched with code-health-119/120 in schema-v2/293-entry Runtime Capsule `sha256:ea01b79e556c440272a144609d0ccb059b303fa9b98d183b916db87984940994` from canonical source `7fdc45d39b923f178fa4d493fa5cede962e03302`. Deep strict codesign passed with ad-hoc identifier `com.openai.root-worker-prototype.runtime.dev`. Exact restart request `call_87eb8aa5efcc48c7bb75ede439b60790`, activation `47f42861-3e5c-4bc3-9c25-6acd954b2129`, source/new launch `32758-1792866218547` -> `32758-1792868749553`, commit/current control revision `340325` / `340336`, payload PID/PGID `10588`, app-server descendant PID `10667`; prepare was `prepared`/sealed and authoritative outcome `completed`/`committed_active`. Selected, committed, external-current and active launch all identify the new release; external-previous is `sha256:9ce6ee3502329ef38c8e178d71558d244a3dda7eae221dd47753f627b9845b76`; pending selection and last failure are null.
  commit: owner `01a89ac68b0c342fc8699c049be5aad36085445a`; canonical merge `4104892a7`

- id: code-health-120-app-server-listing-live-overlay-audit
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `perf/code-health-120-live-directory-evidence-gate`
  task_type: bounded_read_only_listing_projection_audit
  depends_on: canonical `8cd4c9361` and pending-delivery code-health-119; independent of code-health-71
  files: `codex-rs/app-server/src/request_processors/thread_processor/listing.rs` projection/reconciliation helpers and only directly connected live runtime/state/git/directory APIs
  base_commit: `8cd4c9361`
  status: canonical_merged_installed_effective
  objective: Find at most one remaining N-per-row or duplicate live fact read/write owner in `project_listed_threads`, especially lifecycle overlay, persisted reconciliation or live git projection, that can be batched, skipped or narrowed without changing lifecycle authority or notification ordering.
  constraints: Read-only; no protocol/schema/cache/state, no change to metadata-only/history contract, no lifecycle inference rewrite, no loss of stale-status reconciliation, no special casing tool/provider/UI names, and no revisiting code-health-119's store-layer N+1.
  go_gate: Quantify exact per-row operations for cold/live/mixed pages, prove one owner is redundant or batchable using an existing narrow runtime/state boundary, preserve store order and serialized mutations/notifications, and provide a bounded regression matrix. Otherwise NO-GO.
  audit_decision: GO. `project_listed_threads` currently requests directory metadata for all N rows before lifecycle evidence exists, but `apply_live_thread_metadata_overlay` discards it immediately unless `has_live_metadata_evidence` is true. The directory batch itself performs one unavailable-agent query plus per-memory-miss state metadata and possible spawn-root/tree reads, so cold/evidence-false rows create recurring discarded work.
  before_after_ownership: Before, app-server declares directory ownership for N page rows. After, existing bounded lifecycle/git projection first determines evidence; app-server requests the same exact-ID directory API only for E evidence-positive rows in store order, with E≤loaded≤N. E=0 performs zero directory API/query/point reads; lifecycle, git and serialized reconciliation owners remain unchanged.
  implementation_shape: Production only `listing.rs`: collect evidence-positive IDs from completed projections, fetch directory metadata once before the serialized mutation loop, and apply existing overlay unchanged. Prefer a local pure ID-selection helper/test; no runtime/state API or lifecycle-definition change.
  implementation: Single production/test file, +46/-5. Bounded lifecycle/git projection runs first; a pure selector preserves store order and returns only evidence-positive IDs. Empty selection creates an empty map without calling directory runtime; non-empty selection calls the existing exact-ID batch once. The serialized status/reconciliation/notification/metadata loop is unchanged.
  independent_review: Fixed reviewer returned first-round Pass, confirming direct evidence gating, 0/1 directory call structure, preserved ID/store order, unchanged mutation/notification sequencing and metadata precedence.
  next_action: Complete; merged and installed effective.
  validation: Owner selector test, state-DB-only live-running integration test and loaded runtime activity/outcome matrix pass; app-server debug build and diff check pass. Canonical main reran the selector test and app-server debug build successfully.
  delivery: `canonical_merged_installed_effective`; batched with code-health-119/121 in Runtime Capsule `sha256:ea01b79e556c440272a144609d0ccb059b303fa9b98d183b916db87984940994` from canonical `7fdc45d39b923f178fa4d493fa5cede962e03302`; unattended restart and installed-state evidence are recorded under code-health-121 above.
  commit: owner `e3c00a70f5fb874b0bb59b914d2535d4d3cc1f3e`; canonical merge `494c692b2`

- id: code-health-119-rollout-listing-state-db-audit
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `perf/code-health-119-db-only-listing-title-projection`
  task_type: bounded_read_only_listing_performance_audit
  depends_on: canonical `71a581a45` with code-health-116/118 installed effective; independent of code-health-71
  files: `codex-rs/rollout/src/list.rs`, rollout/thread-store listing entrypoints, and direct state-DB/filesystem fallback callers/tests
  base_commit: `71a581a45`
  status: canonical_merged_installed_effective
  objective: Find at most one repeated scan/read/projection owner in thread listing where state-DB candidates and filesystem fallback duplicate work, especially metadata-only navigation paths. The candidate must remove or narrow a complete owner and preserve repair/fallback semantics.
  constraints: Read-only; no index/schema/cache/state, no change to `useStateDbOnly` contract, no eager history, no weakening stale/wrong-path repair, archive/source/provider/sort/cursor filters, or current-segment identity. Treat the two known listing/search test failures as baseline evidence, not permission to fix unrelated behavior.
  go_gate: Map exact production entrypoints and DB-only vs fallback paths; quantify scans/stats/prefix parses/sorts; identify a deletable/narrowable owner with stronger recurring benefit than one cold I/O; prove output/order/repair/error equivalence and a bounded regression matrix. Otherwise NO-GO.
  audit_decision: GO. `useStateDbOnly` active/archived listing already receives complete `ThreadMetadata` rows from each SQL page query, but rollout drops durable initialized title and thread-store then performs a serial `get_thread(id)` for every unique row to recover metadata already present. Across K pages/M rows this is K list queries plus M redundant point reads; the target after-state is the same K page queries and zero per-row reads.
  before_after_ownership: Before, state DB page query owns complete metadata, rollout projects nearly all fields but discards title, and thread-store owns a second per-row DB overlay. After, state-api owns one canonical initialized-title accessor, rollout carries that listing fact, StoredThread receives it, and the DB-only branch deletes the second overlay owner while retaining legacy-index fallback only for missing names. ScanAndRepair keeps its current overlay/retry/repair owner.
  implementation_shape: Narrow changes in state-api thread metadata, rollout list/recorder, thread-store helpers/listing; no app-server production change, schema/index/cache/state or filesystem behavior. `ThreadItem` gains one additive optional title fact; all workspace literals are updated mechanically. DB-only skips per-row DB reads; non-DB paths remain byte-for-byte semantic owners.
  compatibility_gate: `ThreadItem` is public, so the additive field can break external exhaustive struct literals/destructuring. Keep the field optional and additive, document the source-compatibility risk, and do not alter other fields or expose policy. If implementation needs a broader DTO/facade or app-server changes, stop for PM review.
  implementation: Seven target files, +125/-15. State-api owns initialized-title validation; rollout adds one optional title fact and projects it from DB metadata; thread-store projects it to `StoredThread.name`, skips per-row `get_thread` only for DB-only listing, and asks the legacy index only for missing names. ScanAndRepair code and app-server production are unchanged.
  independent_review: Fixed reviewer required two rounds. Round one found and blocked an incorrect `ThreadItem.title` initialization; owner fixed all constructors/projections. Final full review Pass, with the only residual gap being no direct call counter because adding a production seam solely for measurement was rejected.
  next_action: Complete; merged and installed effective.
  validation: Owner state-api 13/13, rollout metadata-fill focused, and thread-store durable-title active/archived projection tests pass; rollout+thread-store no-run and app-server debug build pass; rustfmt/diff pass. Canonical main reran state-api 13/13 and the durable-title DB-only active/archived projection test successfully.
  delivery: `canonical_merged_installed_effective`; batched with code-health-120/121 in Runtime Capsule `sha256:ea01b79e556c440272a144609d0ccb059b303fa9b98d183b916db87984940994` from canonical `7fdc45d39b923f178fa4d493fa5cede962e03302`; unattended restart and installed-state evidence are recorded under code-health-121 above.
  commit: owner `ef265de6135ece7a4fdf11243246e10749444b79`; canonical merge `bc8c2569a`

- id: code-health-118-rollout-single-snapshot-projection-audit
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `perf/code-health-118-rollout-single-snapshot-projection`
  task_type: bounded_cross_crate_performance_architecture_audit
  depends_on: canonical `19b010e93`, code-health-116, and code-health-117 evidence; independent of code-health-71
  files: `codex-rs/rollout/src/list.rs` summary projection/load APIs and `codex-rs/thread-store/src/local/{read_thread,metadata}.rs`, plus exact tests/callers
  base_commit: `19b010e93`
  status: canonical_merged_installed_effective
  objective: Test whether rollout can expose one minimal canonical projection from an already fully parsed item snapshot (or one combined full-load result) so thread-store history reads reuse exactly the existing summary semantics and reduce selected-rollout opens from explicit/fallback 3→1 and live 4→1 without copying rules.
  design_constraint: A small rollout crate API change is allowed only if it exposes existing canonical facts rather than a thread-store policy abstraction. The existing bounded summary path remains for include-history false. Prefer an internal-looking typed result/function with no cache/state and one implementation of preview/head-tail semantics.
  go_gate: Prove exact API shape, all callers, before/after ownership and operation counts; show how existing private `HeadTailSummary`/preview rules become reusable without duplicating or changing semantics; preserve identity, title, SQLite overlay, archive/path/error and snapshot race behavior; quantify diff/test scope and external compatibility risk. Otherwise NO-GO.
  audit_decision: GO. A post-parse `project(&[RolloutItem])` is insufficient because full items discard invalid/nonempty-line positions and outer `RolloutLine.timestamp`, both required by the canonical 10/conditional-210 summary budget and created-at fallback. The minimal viable seam is a rollout-owned single-pass full loader that feeds the same private summary accumulator used by the bounded reader and returns items plus canonical `ThreadItem` and leading-significant SessionMeta facts.
  before_after_ownership: Before, rollout's private bounded reader owns canonical summary while thread-store history paths separately own summary prefix, SessionMeta prefix, full history parse, and live overlay ancestry prefix (explicit/fallback 3 opens; live 4). After, rollout retains one summary algorithm/accumulator and one full snapshot loader; thread-store history paths consume that snapshot once, while non-history paths retain bounded reads and zero full parses.
  implementation_shape: Add a narrow additive non-exhaustive rollout snapshot result and loader, preserve old `load_rollout_items` by delegation, mechanically extract one accumulator without changing preview/line-budget/ghost rules, and add a thread-store snapshot projection path. Do not move title/archive/SQLite/path policy into rollout. Production scope is rollout `list.rs`, `recorder.rs`, `lib.rs` and thread-store `read_thread.rs`; `metadata.rs` only if a proven <10-line visibility/naming adjustment is necessary.
  overdesign_gate: Expected production diff is roughly 210–390 lines due to mechanical extraction. If implementation adds generic callbacks/traits/facades, duplicates summary rules, grows beyond the named files, changes DTO/schema/state, or cannot demonstrate a single algorithm owner and 3/4→1 structural calls, stop and return for PM redesign rather than expanding.
  implementation: Four production files plus one rollout test file. Rollout now has additive non-exhaustive `RolloutSnapshot` and `load_rollout_snapshot`; one private `HeadSummaryAccumulator` is shared by bounded and full readers, while the old items loader delegates unchanged. Thread-store history reads use one snapshot for summary/meta/fork/skills/history and live SQLite overlay; non-history reads retain the bounded path. Production mechanical extraction is roughly +397/-178, core net growth about 219 lines, with no new trait/facade/cache/state or policy movement.
  independent_review: Fixed reviewer returned Pass, specifically confirming invalid nonempty-line budgets, outer timestamp fallback, legacy ghost ordering, additive API compatibility, history/non-history split and live SQLite precedence. Reviewer requested one focused skills assertion for the rare summary-none/meta-valid path; owner added it and final incremental review passed.
  next_action: Complete; retain as recent installed evidence until archive rotation.
  validation: Owner rustfmt/check and diff check pass. Rollout snapshot 3/3; thread-store history-snapshot 1/1, read-thread 26/26, verified-SQLite 2/2, live-writer history 3/3 and resume 1/1 pass; both crates no-run pass. Rollout full suite 87/88 with stable unrelated stale-state-db repair failure; thread-store 103/104 with the same unrelated metadata-title failure recorded under 116. Canonical main reran rollout snapshot 3/3 and thread-store `read_thread_` 26/26 successfully; diff check passes.
  delivery: `canonical_merged_installed_effective`; batched with code-health-116 in complete schema-v2/293-entry Runtime Capsule `sha256:9ce6ee3502329ef38c8e178d71558d244a3dda7eae221dd47753f627b9845b76` from canonical source `dc161d5c2c9a90e3c9e7af2dabb59bf7743e61cc`. Deep strict codesign passed with ad-hoc identifier `com.openai.root-worker-prototype.runtime.dev`. Exact restart request `call_433af1911d86479da60db7f7c15bd8e7`, activation `d14fba74-b0b0-475e-b232-fe4390ee0c5a`, source/new launch `32758-1792863905713` -> `32758-1792866218547`, commit/current control revision `339522` / `339538`, payload PID/PGID `1221`, app-server PID `1240`; prepare was `prepared`/sealed and authoritative outcome `completed`/`committed_active`. Selected, committed, external-current and active launch all identify the new release; external-previous is `sha256:6c9a8a5411c81900e7bb59a7137a0eef19cc32ad32d9a7d11db8727c8c7eeea4`; pending selection and last failure are null. Historical Launcher supervision remains independently degraded and was not mutated.
  commit: owner `44aface132944c554febe9f44432367774db556c`; canonical merge `407e81319`

- id: code-health-117-thread-store-live-history-read-audit
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `refactor/code-health-113-command-wait-compatibility-owner` (read-only audit; fresh branch only after PM GO)
  task_type: bounded_read_only_performance_and_ownership_audit
  depends_on: canonical `97ff48313` including code-health-116; independent of code-health-71
  files: `codex-rs/thread-store/src/local/read_thread.rs`, direct summary/history helpers, and only caller/test evidence necessary to distinguish live/read-by-path/fallback paths
  base_commit: `97ff48313`
  status: audit_completed_no_go
  objective: Determine whether include-history live-writer or explicit rollout-path reads still open/parse the same rollout separately for summary/SessionMeta and full history, and whether one summary-read owner can be removed while deriving exactly equivalent metadata from the single full snapshot.
  constraints: Read-only. Do not modify code; do not extend code-health-116 opportunistically; no cache/index/schema/state, public rollout API change, live/persisted authority change, broad metadata projection rewrite, or weakened title/preview/git/archive/path semantics.
  go_gate: Enumerate exact call chains and repeated operation counts by path, identify the removable old owner, prove all summary fields and fallback/error semantics can be derived from one snapshot, and show a bounded regression matrix. NO-GO if it merely trades a bounded prefix read for unconditional full parsing where history is not already requested, duplicates rollout parsing logic, or needs new retained state.
  decision: NO-GO under the tranche constraints. History reads repeatedly open the selected rollout—explicit/fallback paths perform two bounded prefix reads plus one full read (3 opens), while the live path adds a SQLite metadata fork-ancestry prefix read (4 opens). However, exact summary projection is privately owned by rollout `HeadTailSummary`/`read_head_summary`/preview rules; thread-store cannot derive the same fields from full items without duplicating complex bounded semantics, and the tranche prohibited a rollout API change.
  ownership_evidence: `read_thread_from_rollout_path` owns summary + SessionMeta prefix enrichment, `attach_history_if_requested` separately owns full loading, and live SQLite projection owns another SessionMeta prefix. Include-history false must retain bounded reads and zero full parses. A local 3/4→1 implementation would copy first-meta/preview/image/goal/timestamp/10+210 scan rules and drift from rollout; a 3/4→2 partial change does not satisfy the stated single-snapshot gate.
  next_action: Complete; move the cross-crate canonical projection option into code-health-118 with an explicitly permitted minimal rollout-owned API/refactor.
  validation: Owner completed exact call-chain, operation-count, field-ownership and regression-matrix audit at base `97ff48313`; tracked clean and no build required.
  commit: none

- id: code-health-116-thread-store-rollout-read-ownership-audit
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `perf/code-health-116-thread-store-single-load-history`
  task_type: bounded_read_only_performance_and_ownership_audit
  depends_on: canonical `1b186f7d5`; independent of code-health-71 and completed 114/115 audits
  files: `codex-rs/thread-store/src/local/read_thread.rs`, `live_writer.rs`, and only directly connected path-resolution/history-read helpers and tests
  base_commit: `1b186f7d5`
  status: canonical_merged_installed_effective
  objective: Determine whether rollout read/resolve performs redundant existence, canonicalization, metadata or file-prefix work on real read/resume paths and whether one owner can be deleted or narrowed end-to-end. Prefer a hot-path operation-count reduction with unchanged fallback/error semantics.
  constraints: Read-only first; no implementation, cache/index/schema/state, broad thread-store rewrite, persisted/live ownership change, error swallowing, or weakening thread-id/path/archive validation. Do not count test-only `try_exists` or restate the environment TOML micro-optimization.
  go_gate: Map each candidate's exact call chain and frequency, quantify before/after syscalls/file opens/parses/traversals, name the obsolete owner removed, prove race/error/fallback semantics can remain, and provide a minimal regression matrix. Return NO-GO if the only saving is one cold-path existence check or requires caching/new persisted state.
  audit_decision: GO. On the valid unloaded SQLite-metadata history path, the old boolean validator performs one `try_exists`, one prefix open/read/parse and identity check, then `attach_history_if_requested` opens and fully parses the same rollout again. A single verified full load can reduce `1 stat + 2 opens + prefix parse + full parse` to `1 open + full parse` for every valid unloaded history read, while deleting the separate validator owner and reusing items only within the current call stack.
  before_after_ownership: Before, `sqlite_rollout_path_can_load_history_for_thread` owns existence/filename/leading SessionMeta identity validation and `attach_history_if_requested` independently owns the later full load. After, one narrow local verified-history loader owns filename plus leading-significant-record/expected-thread validation and returns the exact loaded items for direct attachment; the boolean validator and second open disappear.
  implementation_constraints: Production scope only `local/read_thread.rs`; preserve filename validation, read-session-meta leading-significant-record semantics (ignore Event/TurnContext/Compacted/invalid lines; ResponseItem before SessionMeta rejects), SessionMeta-only histories, stale/missing/wrong-id fallback, archived/current-segment/SQLite overlay, include-history false laziness and active-before-archived ordering. No cache/index/schema/state, rollout API change, live-path optimization, writer materialization change, resolver rewrite or error swallowing.
  implementation: Two production files. `read_thread.rs` replaces the stat + validator prefix read + metadata projection prefix read + later full history read with one verified full load whose items and `forked_from_id` are reused in the same call. The old boolean validator is deleted. `metadata.rs` adds a narrow core accepting an already verified `forked_from_id`; the original entry retains its prefix-read behavior for non-target callers. Two inline tests prove leading-significant-record filtering, ResponseItem-before-meta rejection and same-snapshot fork ancestry.
  independent_review: Fixed reviewer required three rounds. Round one blocked because SQLite metadata projection still performed a hidden second prefix read; owner split the narrow projection core and reused snapshot ancestry. Final review Pass after adding a same-Snapshot `forked_from_id` assertion.
  next_action: Complete; retain as recent installed evidence until archive rotation.
  validation: Owner target rustfmt/check passes; verified-history 2/2, `read_thread_` 26/26, live-writer load-history 3/3 and resume 1/1 pass; thread-store no-run passes. Full crate is 102/103 with one stable unrelated failure in `live_thread_observes_appended_items_into_sqlite_metadata` (empty title), outside the changed read/history projection. Canonical main reran verified-history 2/2 and `read_thread_` 26/26 successfully; old validator symbol is absent and diff check passes.
  delivery: `canonical_merged_installed_effective`; delivered in the same complete Capsule and exact restart recorded under code-health-118: release `sha256:9ce6ee3502329ef38c8e178d71558d244a3dda7eae221dd47753f627b9845b76`, source `dc161d5c2c9a90e3c9e7af2dabb59bf7743e61cc`, request `call_433af1911d86479da60db7f7c15bd8e7`, activation `d14fba74-b0b0-475e-b232-fe4390ee0c5a`, authoritative outcome `committed_active`.
  commit: owner `86a05772c1d744b444762990236f7c3308ff61f9`; canonical merge `d9b2f3cb3`

- id: code-health-115-config-state-runtime-ownership-audit
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `refactor/code-health-113-command-wait-compatibility-owner` (read-only audit; create a fresh branch only after PM GO)
  task_type: bounded_read_only_code_health_audit
  depends_on: canonical `217d5ea06`; independent of code-health-71 and completed code-health-114
  files: `codex-rs/config-state/src/**`, plus only directly connected `codex-rs/state-api/src/runtime.rs` / `codex-rs/state/src/runtime.rs` ownership evidence
  base_commit: `217d5ea06`
  status: audit_completed_no_go
  objective: Find at most one high-leverage, fully bounded ownership cleanup or repeated-work reduction with an explicit removable/narrowable old path. Compare config-state parse/merge/diagnostic/fingerprint ownership against state runtime forwarding or projection seams; prefer complete owner deletion over API churn.
  constraints: Read-only audit first. Do not modify files, create abstractions/schema/cache/state, weaken config diagnostics/origin/order semantics, merge state-api DTOs into persistence models, or revisit prior NO-GO candidates. Public APIs require workspace call evidence and external-compatibility caution.
  go_gate: Quantify before/after calls, allocations, I/O, clones, layers or lines; enumerate all callers and exact files; state invariants, regression matrix and why the candidate is stronger than the environment TOML one-I/O micro-optimization. If no candidate clears this gate, return NO-GO.
  decision: NO-GO. The closest candidate is repeated `ConfigLayerStack::origins()` projection: session create/resume/reload can project all enabled layers up to five times while checking five override keys, so a cross-scope caller consolidation could structurally reduce projection calls from 5 to 1. However, the repeated-work owner is in thread-service rather than config-state, actual layer/leaf scale and runtime cost are unmeasured, and config-state-only alternatives require forbidden caching/state or a high-risk fused alias/origin traversal with no ownership deletion. Diagnostics raw-TOML reuse would weaken fresh-file/span semantics; fingerprint and layer projection have no repeated-call evidence; state runtime has zero config-state projection coupling.
  caller_evidence: `origins()` has four direct workspace sites: two production (`thread-service/src/session/session/configuration.rs`, `app-server/src/config_manager_service.rs`) and two test copies. The thread-service checks have three lifecycle callers each and together can trigger up to five full projections. Config diagnostics public entries each have one production caller; config layer constructors fingerprint once each; `as_layer()` has one conditional production caller. Public `codex-config` re-exports have unknown external compatibility and do not reduce runtime work.
  prohibited_followup: Do not implement caller sharing without a call-count seam plus representative layer/leaf benchmark or profile showing material cost. Do not add origin caches/state, fuse alias canonicalization into origin traversal, reuse potentially stale raw TOML for diagnostics, merge persistence DTOs, or delete public compatibility re-exports based only on workspace callers.
  next_action: Complete; pause this region and select a different bounded boundary for code-health-116.
  validation: Owner completed a read-only full target-file and workspace-caller audit at exact base `217d5ea06`; tracked clean, only the existing untracked artifacts, no tests/build required.
  commit: none

- id: code-health-114-environment-exec-server-bounded-audit
  owner: /self
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: `main`
  task_type: bounded_read_only_code_health_audit
  depends_on: canonical `2a45850c5`; independent of code-health-71
  files: read-only audit of `codex-rs/exec-server/src/environment_toml.rs`, `environment.rs`, RPC/client ownership, and workspace `try_exists` sites
  base_commit: `2a45850c5`
  status: audit_completed_no_go
  decision: NO-GO. Replacing the environment TOML `try_exists` + read sequence could reduce the present-file startup path from two filesystem operations to one and remove a small TOCTOU window, but this runs once at startup and does not justify a tranche. The sampled exec-server manager, RPC and client methods have real production or focused-test consumers; no obsolete facade or compatibility owner can be deleted end-to-end.
  prohibited_followup: Do not repackage the environment TOML micro-optimization, `pending_request_count` test seam, live environment upsert path, or client session cleanup as a high-leverage tranche without new measured evidence or a larger complete ownership deletion.
  validation: Workspace-wide symbol counts and targeted source inspection only; no files changed and no build/restart required.
  next_action: Complete; choose a different bounded ownership boundary for code-health-115.
  commit: canonical documentation `aa38667f5`

- id: code-health-113-command-wait-compatibility-owner
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `refactor/code-health-113-command-wait-compatibility-owner`
  task_type: command_service_dead_compatibility_cleanup
  depends_on: canonical `675ab200f`; independent of code-health-71
  files: `codex-rs/command-service/src/unified_exec/mod.rs`, `process_manager.rs`, and only directly affected existing command-service tests
  base_commit: `675ab200f`
  status: canonical_merged_installed_effective
  design_intent: Delete the zero-consumer per-process exit subscription and one-shot wait compatibility owners, and stop retaining an unused transcript Arc in every registry entry, without changing the real streaming/exit-watcher or typed begin/finish wait paths.
  current_problem_model: `ProcessExitSubscription` and its wait methods are produced only by `subscribe_process_exit`, which has zero workspace callers. `wait_for_command_notification` is a zero-caller wrapper around the real begin/finish command-wait state machine. `ProcessEntry.transcript` is read only by the dead subscription path and otherwise just stores an extra clone; active streaming and exit watcher each retain their own local Arc.
  measurement_contract: This is primarily dead-owner deletion, not wall-clock optimization. Each stored background process's registry-held transcript Arc goes 1→0; stream/output/exit watcher transcript allocation and processing remain unchanged. All deleted callable paths have zero current consumers.
  invariants: Preserve process lifetime, output streaming and HeadTailBuffer contents, exit cancellation/output-drained order, ExecCommandEnd aggregation, notification filtering, network approval cleanup, registry removal/id reuse, and begin/finish wait pending/completed/timeout semantics.
  prohibited_paths: Do not delete or merge `UnifiedExecManagerHandle`; no poll_event/command notification, lifecycle, buffer, network approval, sandbox/Windows, API/protocol/schema changes; do not remove transcript ownership from actual streaming or exit watchers.
  expected_shape: Purely delete `ProcessExitSubscription`, producer/methods, zero-caller wait wrapper, `ProcessEntry.transcript`, its initialization clone/imports and dead-code allowances. No replacement abstraction.
  regression_matrix: Exact old symbols and registry transcript field zero; unified exec foreground/background/exit aggregation; begin+finish notification pending/completed/timeout; async watcher output-drained/manager removal; pruning/id reuse/network approval cleanup; command-service full tests; thread-service affected compile/focused tool dispatch; app-server all-target no-run/debug build; rustfmt/diff; fixed reviewer Pass.
  implementation: Purely deleted `ProcessExitSubscription`, its methods and producer, the zero-caller one-shot wait wrapper, and `ProcessEntry.transcript` plus its registry-held clone/import/allowance. Real streaming and exit watchers retain their local transcript ownership; the typed begin/finish wait state machine is unchanged. Two production files, -54 lines with no replacement abstraction.
  independent_review: Fixed reviewer returned final Pass in one round, confirming zero old-symbol residue, preserved watcher ownership/aggregation, one fewer registry strong reference per process, and unchanged lifecycle/notification/buffer/network-approval paths.
  next_action: Complete; retain as recent installed evidence until the next progress archive rotation.
  validation: Owner: command-service 32/32 passes; thread-service no-run, app-server all-target no-run and debug build pass; target rustfmt/diff check pass. Canonical main reran command-service 32/32 successfully. Broad thread-service run and lifecycle-trace filter hit known unrelated stack/DisabledToolService fixtures before this changed path.
  delivery: `canonical_merged_installed_effective`; batched with code-health-112 in complete Runtime Capsule `sha256:6c9a8a5411c81900e7bb59a7137a0eef19cc32ad32d9a7d11db8727c8c7eeea4` from canonical source `cd6f5f04941b87a97b6703e17fd3ad4e18f57676`. Exact restart request `call_e3bfb35c145d4ee7aa774d58a0670268`, activation `9967a085-e5ea-4ffe-af58-011aac6e27c9`, old/new launch `32758-1792862075491` -> `32758-1792863905713`, commit/verified control revision `338870` / `338882`, payload PID `90296`, app-server PID `90302`; active/external-current select the new release, external-previous retains `sha256:971050b1e7df7dfa948cab3cd2d093721b143eb3f40d489a5d027dbf36970df6`, and pending selection/last failure are null. The durable prepare report was `blocked`/unsealed because unrelated native thread `01a16eec-...` had already failed, while the authoritative restart outcome completed as `committed_active`; this unrelated failed thread was not expanded into a tranche blocker.
  commit: owner `35b6cc5dc18fa48a2875206707d580b06d835b3f`; canonical merge `55d35bc0f53456c5f8b311c58ecff03b72405868`

- id: code-health-112-code-mode-lazy-dispatch-planning
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `perf/code-health-112-code-mode-lazy-dispatch-planning`
  task_type: tool_service_dispatch_planning_optimization
  depends_on: canonical `93642492d`; independent of code-health-71
  files: `codex-rs/tool-service/src/lib.rs`, `src/domains/mod.rs`, and only if required for a pure payload predicate/test `src/domains/code_mode.rs`
  base_commit: `93642492d`
  status: canonical_merged_installed_effective
  design_intent: Stop CodeMode dispatch from building the complete provider-facing tool surface when the current payload only needs wait handling or execution definitions, while leaving normal model-visible specs and exec security filtering unchanged.
  current_problem_model: Dispatch currently calls full `domains::model_visible_specs` for every CodeMode request before payload discrimination. That plans 14 base domains, merges namespaces, scans/projects/sorts prompt definitions and builds top-level exec/wait specs. Wait consumes none of it; exec separately rescans the nested specs into filtered augmented execution definitions and does not consume the prompt-only CodeMode plan.
  measurement_contract: Per wait or unsupported CodeMode payload, full model-visible planning goes 1→0. Per valid exec, full model-visible planning and prompt-plan scan go 1→0 while required base/nested planning and execution-definition filtering remain 1. Prove this structurally or with a narrow call-count seam; do not claim wall-clock improvement.
  invariants: Normal model-visible spec order/content, namespace merge, environment gate and exec/wait schema/descriptions remain exact. Valid exec uses the same request inputs and retains nested allowlist, augmentation, sort/dedup and approval/security behavior. Wait parsing/yield/terminate/max-token/cell lifecycle/image sanitization remain. Unsupported payload keeps the same error text and goes through the same CodeMode dispatch/error path; tracker/display/goal/cancellation/session ordering remain.
  prohibited_paths: No cross-turn cache/state/facade; no ToolServiceApi/protocol/schema/runtime execution changes; no allowlist or approval weakening; no MCP/restart/Launcher/UI/Windows changes; do not reuse prompt definitions as execution definitions or branch to a new error in `lib.rs`.
  expected_shape: Split the 14-domain base/namespace planner into a nested-spec helper. Normal `model_visible_specs` appends unchanged `code_mode::specs`. Dispatch constructs nested specs only for the exact valid exec+Custom payload; wait and unsupported payload pass no nested specs and retain CodeMode's own validation/error. Prefer a pure payload predicate test seam over runtime counters.
  regression_matrix: Predicate matrix for valid exec, valid wait and both unsupported payloads; unchanged model-visible plan shape/snapshots; exec enabled-tool filter/augment/sort/dedup; wait yielded/terminated/invalid args and unsupported payload error; tool-service crate tests; app-server all-target no-run and debug build; target rustfmt/diff; fixed reviewer Pass.
  measurement: Wait and unsupported payloads reduce full model-visible planning from 1 to 0. Valid exec keeps base/nested planning and execution-definition scan at 1 each, while full model-visible planning, prompt-only CodeMode planning and both top-level spec constructions go 1 to 0.
  implementation: Extracted the original 14-domain/namespace merge as `model_visible_nested_specs`; normal model-visible planning appends unchanged CodeMode specs. A pure predicate matching the existing plain exec + Custom branch controls dispatch-time nested planning; wait/unsupported pass no planned specs and retain the original CodeMode dispatch/error path. Three target files changed, +87/-19; no cache, state, facade, API or schema.
  independent_review: Fixed reviewer returned final Pass in one round, confirming predicate/dispatch equivalence, unchanged normal spec shape/order, retained execution security transforms and async accounting, and sufficient 1/0/0/0 structural coverage.
  next_action: Complete; retain as recent installed evidence until the next progress archive rotation.
  validation: Owner: codex-tool-service 113/113 passes; app-server all-target no-run and debug build pass; target rustfmt and diff check pass. Canonical main reran codex-tool-service 113/113 successfully. An extra thread-service trace test hits the known `DisabledToolServiceForTests` get_goal fixture failure before the changed production path and remains outside scope.
  delivery: `canonical_merged_installed_effective`; delivered in the same complete Runtime Capsule and exact restart recorded under code-health-113: release `sha256:6c9a8a5411c81900e7bb59a7137a0eef19cc32ad32d9a7d11db8727c8c7eeea4`, source `cd6f5f04941b87a97b6703e17fd3ad4e18f57676`, request `call_e3bfb35c145d4ee7aa774d58a0670268`, activation `9967a085-e5ea-4ffe-af58-011aac6e27c9`, authoritative outcome `committed_active`.
  commit: owner `eec8bec7e9e1153ebc9c356604a739507bb4baa4`; canonical merge `d88e549ef5083cf1af6ae7104b0cf8103e8beb0d`

- id: code-health-110-config-reload-runtime-narrowing
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `refactor/code-health-110-config-reload-runtime-narrowing`
  task_type: app_server_mixed_facade_narrowing
  depends_on: canonical `54c764064`; independent of code-health-71
  files: `codex-rs/app-server/src/request_processors/config_processor.rs`, only if type inference requires it `message_processor.rs`, and existing config/apps integration tests
  base_commit: `54c764064`
  status: canonical_merged_installed_effective
  design_intent: Remove the stable plugin-runtime getter from the mixed `ConfigRuntime` facade, delete that old facade path/name, and retain only a narrow reload-side-effect runtime with its real fake/counter test value.
  current_problem_model: `ConfigRuntime` mixes one stable `SharedPluginRuntime` getter used once by Apps enablement with two ordered reload side effects used once each. Production has one `ThreadService` impl; `FakeConfigRuntime` provides meaningful counters only for the two reload effects. The plugin getter is forwarding-only and has no behavior assertion.
  invariants: After a successful config write and only when `reload_user_config=true`, load latest config, await live runtime config refresh, then queue best-effort MCP refresh; write failure or false flag triggers neither. Apps enablement preserves feature/auth gates, plugin runtime identity, spawn point, cache invalidation and response/notification order.
  prohibited_paths: No change to `mcp_refresh.rs`; no merging the two reload effects into an opaque closure; do not delete fake/counters; no AppsRequestProcessor, plugin/account, catalog, MCP processor, protocol/schema/UI/restart changes; no performance claim.
  expected_shape: Constructor accepts concrete `Arc<ThreadService>`, clones its stable `SharedPluginRuntime` into an explicit field, and coerces the same service to a narrowly renamed reload runtime. Delete `ConfigRuntime`, both plugin getter impls and the fake plugin field. Preserve the two-method fake/counter seam; do not store a broad concrete service field or add another facade.
  regression_matrix: Existing three batch-write 0/1 counter tests; experimental Apps enablement refresh; config write/batch/reload/failure cases; exact old symbol zero and constructor caller one; app-server all-target no-run and debug build; target rustfmt/diff; fixed reviewer Pass.
  implementation: Replaced the mixed facade with `ConfigReloadRuntime`, containing only the two ordered reload effects and their real fake/counter seam. The processor constructor takes concrete `Arc<ThreadService>`, stores the stable `SharedPluginRuntime` directly and coerces the same service only to the narrow reload runtime. Old `ConfigRuntime`, production/fake plugin getters, fake plugin field and generic bound are deleted. One file changed, +25/-36.
  independent_review: Fixed reviewer returned final Pass in one round, confirming Arc identity, reload ordering/failure gates, Apps enablement behavior, retained fake counters and zero old-symbol residue.
  next_action: Complete. Canonical merge, validation, batched Capsule build and unattended installed-state acceptance are finished.
  validation: Owner: batch-write counters 3/3, Apps enablement 1/1 and config RPC 16/16 pass; app-server all-target no-run and debug build pass; target rustfmt/diff check pass. Canonical main reran batch-write counters 3/3 and Apps enablement 1/1 successfully.
  delivery: Batched with code-health-109 in schema-v2 Runtime Capsule `sha256:971050b1e7df7dfa948cab3cd2d093721b143eb3f40d489a5d027dbf36970df6`, 293 verified entries, built from canonical completion `76dad4fbc`. Exact `/self` request `call_cf46a52bfb3c41108e9ed08d8d06893f` completed unattended: durable intent is consumed/completed with sealed prepare and `committed_active` proof for activation `8d84ac9e-aaba-4f40-a4f3-79ef7b9e858d`. Source launch `32758-1792860504124` on `sha256:b7e8d276...e365d` transitioned to launch `32758-1792862075491`; commit revision `337908`, verified revision `337919`. Active selection and externalCurrent match the new release; externalPrevious is the source release; pendingSelection and lastFailure are null. Payload PID/PGID `79732` and app-server PID `79816` run from the new artifact. Deep strict codesign passes. Goal/thread remain active; existing degraded supervision evidence was not mutated.
  commit: owner `f7a9d871747862eb32bbbc08e389f7893c71ddbb`; canonical merge `c74e82efc43d3b8fd4c6974d9c5dfff5d8efc0a3`

- id: code-health-109-apps-runtime-single-getter-facade
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `refactor/code-health-109-apps-runtime-single-getter-facade`
  task_type: app_server_zero_value_facade_removal
  depends_on: canonical `e217cd56e`; independent of code-health-71
  files: `codex-rs/app-server/src/request_processors/apps_processor.rs`, only if type inference requires it `message_processor.rs`, and existing apps-list tests
  base_commit: `e217cd56e`
  status: canonical_merged_installed_effective
  design_intent: Delete the single-getter `AppsRuntime` facade and store the stable shared plugin runtime directly, while preserving the independent provider-neutral live-thread inspection boundary and all apps-list behavior.
  current_problem_model: `AppsRuntime` has one `plugin_runtime()` method, one `ThreadService` implementation and no fake or alternative consumer. The sole processor construction passes one `Arc<ThreadService>` for both this facade and `LiveThreadInspectionRuntime`; the getter only clones the stable `state.plugin_runtime` Arc, while live inspection has real thread-scoped semantics and must remain.
  invariants: Preserve feature/auth/workspace gates, thread-scoped Apps feature lookup and ThreadNotFound error, spawn timing, plugin runtime object identity/lifetime, auth snapshot, force-refetch, accessibility/directory join, notification order, pagination and cache fallback.
  prohibited_paths: No change to ConfigRuntime, MCP refresh, plugin-service API, ThreadService public API, apps caching/behavior, protocol/schema/UI/Windows; no new or combined facade; no performance claim.
  expected_shape: Delete `AppsRuntime`, its impl, dyn field/bound/coercion and sole getter call. Constructor accepts the same concrete `Arc<ThreadService>`, clones its stable `SharedPluginRuntime` once into an explicit field and coerces the same service only to the retained `LiveThreadInspectionRuntime`. Do not store a new broad ThreadService field.
  regression_matrix: Exact removed-symbol and constructor wiring inventory; core apps-list behavior suite including policy/auth/thread feature, projection, ordering, wait/interim/pagination/force-refetch/cache preservation; experimental Apps enablement refresh; app-server all-target no-run and debug build; target rustfmt/diff; fixed reviewer Pass.
  implementation: Deleted the `AppsRuntime` trait, sole `ThreadService` impl, dyn field/bound/coercion and request-time getter. `AppsRequestProcessor` now clones the stable `SharedPluginRuntime` once at construction and retains the same `Arc<ThreadService>` only through the independent `LiveThreadInspectionRuntime` coercion. One file changed, +8/-22, with no replacement abstraction.
  independent_review: Fixed reviewer returned final Pass in one round, confirming stable Arc equivalence, retained inspection boundary, unchanged gates/spawn timing and zero old-symbol residue.
  next_action: Complete. Canonical merge, validation, batched Capsule build and unattended installed-state acceptance are finished.
  validation: Owner: apps-list integration filter 12/12 passes including experimental Apps enablement refresh; app-server all-target no-run and debug binary build pass; target rustfmt and diff check pass; exact removed symbols are zero. Canonical main reran the same apps-list integration filter 12/12 successfully and confirmed zero old-symbol residue.
  delivery: Batched with code-health-110 in Runtime Capsule `sha256:971050b1e7df7dfa948cab3cd2d093721b143eb3f40d489a5d027dbf36970df6` from canonical completion `76dad4fbc`; unattended restart and installed-state evidence are recorded on code-health-110 above.
  commit: owner `3ae3ebdc6e193ef377684169df2bd2c9824cfb15`; canonical merge `951e629e007419c30297dd11082dcc8ca312b0a6`

- id: code-health-108-effective-plugin-change-single-owner
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `refactor/code-health-108-effective-plugin-change-single-owner`
  task_type: app_server_production_ownership_dedup
  depends_on: canonical `258db8ff0`; independent of code-health-71; must reuse but not modify code-health-105 MCP refresh ownership
  files: `codex-rs/app-server/src/request_processors/plugins.rs`, `account_processor.rs`, only necessary constructor wiring in `message_processor.rs`, and directly affected existing tests
  base_commit: `258db8ff0`
  status: canonical_merged_installed_effective
  design_intent: Give the effective-plugin-change side effect one app-server-local concrete owner and delete two single-implementation processor facades, without changing plugin/account event timing or MCP refresh behavior.
  current_problem_model: `PluginProcessorRuntime` and `AccountRuntime` each have only `ThreadService` implementations and no fake/provider alternative. Both implementations duplicate the same spawned sequence: clear plugin cache, clear skill cache, list live thread ids, return when empty, otherwise queue one best-effort MCP refresh. Plugin and account constructors receive the same `Arc<ThreadService>`, so the duplicated dyn ownership has no current polymorphic value.
  invariants: Preserve `tokio::spawn` fire-and-forget behavior, plugin-before-skill cache clearing, clearing before the empty-live-thread gate, one live-id read, zero MCP queue for no live threads, one best-effort queue for nonempty live threads, callback `Send + Sync + 'static` capture behavior, account config-load failure handling and login/logout notification ordering, plugin install/uninstall/startup callback timing, `restriction_product` semantics, and uninstall reload-failure cache-only fallback.
  prohibited_paths: No new facade/trait/cache/schema/state; no change to `mcp_refresh.rs`, plugin-service API, protocol or provider runtime; no claim of performance improvement from code duplication alone; do not fold uninstall reload-failure cache-only behavior into the shared spawned path.
  expected_shape: Add the narrowest app-server-local concrete free function owning the spawned effective-change sequence. Delete both single-impl runtime traits and their duplicate `ThreadService` impls; processors hold/use `Arc<ThreadService>` directly. Keep account remote-installed-cache orchestration local via a private/free helper, and read restriction product directly from ThreadService. If facade deletion creates unexpectedly broad churn, stop and report rather than declaring a forwarding-only partial cleanup complete.
  measurement_contract: This is ownership dedup, not a wall-clock optimization. Behavior evidence must prove each callback invocation clears each cache once, reads live ids once, queues zero refreshes when empty and one best-effort refresh when nonempty; two callback invocations dispatch independently once each.
  regression_matrix: Shared effective-change zero/nonzero-live-thread and repeated-callback behavior; existing MCP best-effort family; plugin startup remote sync; local/remote install/uninstall including reload-failure cache-only; remote cache callback; account login/device completion/logout smoke; app-server all-target no-run and debug build; target rustfmt/diff check; fixed reviewer Pass.
  implementation: `plugins.rs::spawn_effective_plugins_changed_task` is now the sole app-server-local concrete owner. Both processors directly hold `Arc<ThreadService>`; both single-impl traits, duplicate impl bodies, dyn coercions and generic constructor bounds are deleted. Account remote-cache orchestration remains private and calls the shared owner on success; restriction product reads the concrete service; uninstall reload-failure remains cache-only. A private no-state sequencing helper provides a narrow production-path test seam without adding a runtime abstraction. Final diff is 2 files, +222/-155.
  independent_review: Fixed reviewer completed two rounds and returned final Pass after one stale `Product` import was removed; it confirmed the async/callback/cache/gate/MCP and fallback invariants and found no remaining test gap.
  next_action: Complete. Canonical merge, focused validation, batched Capsule build and unattended installed-state acceptance are finished.
  validation: Owner: new sequence call-count tests 2/2 pass; app-server MCP refresh family 10/10 passes; focused startup/plugin install/uninstall/account login/logout cases pass; app-server all-target no-run and debug app-server build pass; target rustfmt and diff check pass. Canonical main reran the sequence tests 2/2, MCP family 10/10 and debug app-server build successfully. The retained uninstall config-reload failure branch has no dedicated existing dynamic harness, remains source-identical and was statically checked by reviewer.
  delivery: Batched with code-health-107 in schema-v2 Runtime Capsule `sha256:b7e8d276988555107b8453eef5c1e94053034195b25c9431bacd3e94292e365d`, 293 verified entries, built from canonical completion `583812258733dfef69eb4c5b4fb7d74bd6c49dd7`. Exact `/self` request `call_f136aa4568294bf98e3a13e95fdc9131` completed unattended: durable intent is consumed/completed with sealed prepare and `committed_active` proof for activation `02ed29db-90b6-4a4b-a87c-de154a97310d`. Source launch `32758-1792858509164` on `sha256:de3460af...e6013` transitioned to launch `32758-1792860504124`; commit revision `336118`, verified control revision `336133`. Active selection and externalCurrent match the new release; externalPrevious is the source release; pendingSelection and lastFailure are null. Payload PID/PGID `58712` and app-server PID `58730` run from the new artifact. Deep strict codesign passes with ad-hoc identifier `com.openai.root-worker-prototype.runtime.dev`. Goal/thread remain active; existing degraded supervision evidence was not mutated.
  commit: owner `d97c73d3529ac036844c375f713bb638ae8e8630`; canonical merge `055fda1d2e648d6bbed54391baa72034752b5c3f`

- id: code-health-107-thread-service-test-api-surface
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `refactor/code-health-107-thread-service-test-api-surface`
  task_type: thread_service_test_api_ownership_cleanup
  depends_on: canonical `6ab0f9b1f`; independent of code-health-71
  files: `codex-rs/thread-service/src/agent/control.rs`, `thread/codex.rs`, `thread/manager.rs`, existing `test_support.rs` or a narrower local test extension, and directly affected control/manager tests
  base_commit: `6ab0f9b1f`
  status: canonical_merged_installed_effective
  design_intent: Delete truly dead AgentControl helpers and move remaining test-only thread/manager conveniences out of production concrete-type impls into an explicit narrow test-support owner, without changing runtime behavior or widening public feature surface.
  current_problem_model: Exact inventory found `interrupt_agent`, `agent_thread_enabled`, `agent_subtree_is_active` and `agent_descendants_are_active` with definitions but zero callers. `CodexThread::inject_user_message_without_turn` has four callers only in agent control tests, and `ThreadManager::state_db` has two callers only in manager tests. All are exposed from production-owned concrete impls under test/test-support gates and rely on dead-code allowances, despite being fixture conveniences.
  invariants: Preserve the six live test callers' exact async ordering, message injection behavior and `StateDbHandle` clone semantics; preserve all production AgentControl/CodexThread/ThreadManager behavior and public test-support features legitimately used by other crates; do not touch `Session::build_initial_context` or real compact/runtime APIs.
  prohibited_paths: No deletion based only on ordinary `rg` without feature-consumer inventory; no new general-purpose production API, broad test harness rewrite, protocol/runtime behavior change, fixes for unrelated lifecycle/reconstruction failures, restart/UI/Windows changes.
  expected_shape: Prove workspace feature consumers and exact symbols. Delete the four zero-consumer wrappers and allowances. Express the two required test capabilities as the narrowest existing test-support free helper or extension using existing primitives, migrate six callers mechanically, and remove the concrete-type methods rather than renaming them.
  regression_matrix: Exact old-symbol search; four agent-control injection cases; two manager state-db cases; thread-service test-support feature/all-target no-run; thread-service lib check; relevant focused control/manager tests; rustfmt/diff check; fixed reviewer Pass.
  consumer_correction: Exact resolution showed the two manager-test `source.thread.state_db()` calls target production-used `CodexThread::state_db`, which also serves thread metadata/state-DB registration and a memory-service test adapter; that method remains. The actual `ThreadServiceState::state_db` wrapper had zero workspace callers and is the deleted manager helper.
  implementation: Deleted four zero-consumer AgentControl helpers plus zero-consumer `ThreadServiceState::state_db`. Replaced the concrete `CodexThread::inject_user_message_without_turn` test convenience with a crate-private `cfg(test)` free helper in `thread/codex.rs`; its four unit-test callers were migrated mechanically with the body, fallback, await order and locks unchanged. Final diff is 5 files, +54/-101, with no Cargo.lock or unrelated churn.
  independent_review: Fixed reviewer completed three rounds and returned final Pass after two import-cleanup findings were corrected; no remaining finding or test gap.
  next_action: Complete. Canonical merge, focused validation, batched Capsule build and unattended installed-state acceptance are finished.
  validation: Owner: thread-service `--features test-support --all-targets --no-run` passes; thread-service lib check passes; two representative injection tests pass; both manager retained-path tests pass; target rustfmt and diff check pass. Canonical main reran the lib check and the same four passing focused tests successfully; exact search confirms the five deleted methods are absent and the new helper has exactly four crate-unit-test callers. One lifecycle test still hits the known baseline stack overflow and one reconstruction test still hits the known extra developer-context assertion, both outside this tranche and unchanged.
  delivery: Batched with code-health-108 in Runtime Capsule `sha256:b7e8d276988555107b8453eef5c1e94053034195b25c9431bacd3e94292e365d` from canonical completion `583812258733dfef69eb4c5b4fb7d74bd6c49dd7`; unattended restart and installed-state evidence are recorded on code-health-108 above.
  commit: owner `295ec03a8d043215564c9fed379cda553e584d85`; canonical merge `345bc3be4bb73e124ea15272bd5e885ffc1239ff`

- id: code-health-106-raw-history-test-support-owner
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `refactor/code-health-106-raw-history-test-support-owner`
  task_type: thread_service_test_ownership_cleanup
  depends_on: canonical `35b12b5e7`; independent of code-health-71 and code-health-105 delivery
  files: `codex-rs/thread-service/src/session/events_history.rs`, `state/session.rs`, existing thread-service test-support helpers, and only tests currently calling raw `replace_history`
  base_commit: `35b12b5e7`
  status: canonical_merged_installed_effective
  design_intent: Remove raw full-history replacement from production `Session`/`SessionState` ownership when every real consumer is test setup, and give that mutation an explicit narrow test-support owner without changing production compact/reconstruction semantics.
  current_problem_model: `Session::replace_history` and `SessionState::replace_history` are production-visible methods hidden by `allow(dead_code)`, yet exact inventory found roughly 27 consumers exclusively in test modules. They replace full model history and reference context and reset compact-window start, behavior used to construct tests rather than a runtime contract. Production compaction uses distinct `replace_compacted_history` and `replace_history_with_compact_window_start` paths that must remain.
  invariants: Preserve exact test fixture semantics, locking/order, reference context and `compact_window_start = None`; preserve production compact/reconstruction methods and behavior; retain any workspace `test-support` feature consumers explicitly required by policy; do not touch known turn-reconstruction failure assertions beyond mechanical setup migration.
  prohibited_paths: No production history behavior change, no deletion of production compact APIs, no direct private-state mutation that bypasses existing lock/invariants, no broad Session test harness rewrite, no schema/persistence/context change, no bundling fixes for existing wide-test failures, no restart/UI/Windows changes.
  expected_shape: First prove all exact consumers and decide the existing test-support feature policy. Move the raw mutation behind the narrowest existing `cfg(test)` or explicit test-support extension/helper, implemented by the canonical locked history replacement primitive. Migrate callers mechanically, delete both production-visible wrappers and dead-code allowances, and avoid a new general-purpose production API.
  regression_matrix: State session raw replacement semantics; focused stream events, guardian, permissions/tools, context/history, runtime features and turn-flow callers; compact-window reset and reference-context assertions; thread-service test-support/all-target compile; relevant focused compact/history tests; rustfmt/diff check; fixed reviewer Pass.
  consumer_and_policy_evidence: Base inventory found two production method definitions plus 29 calls: 27 Session fixtures and two SessionState semantics, all inside thread-service's own `cfg(test)` modules. Workspace has cross-crate `thread-service/test-support` consumers, but none call raw history replacement, so the helper does not expand feature/public surface.
  implementation_progress: Added `session/history_test_support.rs`, declared only as `#[cfg(test)] pub(crate)`, with explicit Session and SessionState test extensions. Session retains one state lock with no await inside and delegates to the state helper; the state helper calls canonical `replace_history_with_compact_window_start(items, reference, None)`. All 29 callers mechanically use `replace_history_for_test`; the two production-visible wrappers and dead-code allowances are deleted. A state assertion proves an existing compact window resets to None; production compact/reconstruction APIs are unchanged.
  independent_review: Fixed reviewer returned static Pass, confirming cfg/feature visibility, exact trait imports, single-lock behavior, semantic equivalence and no missed external consumer.
  implementation: Added a crate-private `cfg(test)` history support extension implemented solely through the canonical locked replacement primitive. All 29 test callers now use `replace_history_for_test`; both production-visible raw replacement wrappers and dead-code allowances are deleted. Production compact/reconstruction APIs and code are unchanged.
  next_action: Complete. Canonical merge, batched complete Capsule build and unattended installed-state acceptance are finished.
  validation: Owner: exact state/stream/guardian/permissions/context/turn-flow/auto-compact tests pass; compact family 29/29 passes; thread-service test-support all-target no-run passes; target rustfmt and diff check pass. The thread_rollback filter has four independent pre-existing `Arc::get_mut` setup failures before helper invocation. Canonical main reran the compact family 29/29 successfully.
  delivery: Batched with code-health-105 in schema-v2 Runtime Capsule `sha256:de3460af01a699d6757f7aa7b5f408278b90c898853d4f7378d0444a2d6e6013`, 293 verified entries, built from canonical completion `8c48ccde17160b8d9a30ed9812d7550e3475a27e`. Exact `/self` request `call_a54d3a51e07c4465a372222710d5d431` completed unattended: durable intent is consumed/completed with sealed prepare and `committed_active` proof for activation `03a79745-2aa4-4d31-bd3e-4bf8e91e600c`. Source launch `32758-1792857026050` on `sha256:16294a1f...8b5f` transitioned to launch `32758-1792858509164`; commit revision `335642`, verified revision `335658`. Selected, committed and externalCurrent match the new release; externalPrevious is the source release. Payload PID/PGID `51338` and app-server PID `51343` run from the new artifact. Deep strict codesign passes with ad-hoc identifier `com.openai.root-worker-prototype.runtime.dev`. Goal/thread remain active; existing degraded supervision evidence was not mutated.
  commit: code `03d884c46`; canonical merge `8fab82f69`; completion record pending

- id: code-health-105-mcp-refresh-snapshot-plan-dedup
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `perf/code-health-105-mcp-refresh-snapshot-plan-dedup`
  task_type: app_server_performance_optimization
  depends_on: canonical `1fcbea911`; independent of code-health-71
  files: `codex-rs/app-server/src/mcp_refresh.rs`, directly affected MCP refresh tests, and only if necessary the existing config loader seam in `config_manager.rs`
  base_commit: `1fcbea911`
  status: canonical_merged_installed_effective
  design_intent: Within one MCP refresh operation, rebuild and plan an identical `LiveThreadConfigRefreshSnapshot` once rather than once per live thread, while retaining per-thread snapshot reads and all strict/best-effort semantics.
  current_problem_model: Both strict and best-effort refresh list live thread ids and read each thread's typed refresh snapshot. `plan_refreshes` then unconditionally calls `load_latest_config_for_thread_refresh_snapshot` and MCP planning for every successful thread, so N threads with equal cwd/session layers repeat the same config discovery, file I/O and server planning N times. `LiveThreadConfigRefreshSnapshot` already has typed equality; no runtime/schema change is needed.
  measurement_contract: Before optimization, add or use an injected loader/planner call counter proving two or more equal snapshots perform duplicate rebuilds. After optimization the same snapshots perform one rebuild/plan, distinct snapshots perform one each. Report the measured call-count before/after; do not claim wall-clock gains without a stable benchmark.
  invariants: Continue reading every live thread snapshot; preserve per-thread ThreadNotFound/error classification, queue order, buffered concurrency, strict default-config preflight and all-planning-before-any-queue atomicity, best-effort per-item warning/continuation, refresh config content, hot-update visibility and one submitted refresh command per eligible thread.
  prohibited_paths: No cross-call cache, watcher, global state, shared API/schema change, Hash requirement added to shared snapshot types, removal of strict preflight without separate proof, broad MCP/config refactor, behavior change for failures, restart/Launcher/UI/Windows changes.
  expected_shape: Add the smallest per-call resolved-plan grouping/cache inside existing app-server planning. Prefer a bounded linear group keyed by snapshot equality if shared types are not Hash. Reuse one built `McpServerRefreshConfig` for equal snapshots and clone the small typed result into per-thread queue items. Keep thread-specific facts and commands separate.
  regression_matrix: Existing strict/best-effort MCP refresh tests; equal snapshot loader/planner call count; distinct snapshots; one snapshot-group failure isolation in best effort; strict planning failure queues nothing; ThreadNotFound tolerance; queue order and one command per eligible thread; app-server debug build/all-target compile; rustfmt/diff check; fixed reviewer Pass.
  measurement: Existing injected `CountingThreadConfigLoader` proves two equal snapshots previously caused two config loads/plans; the 100-equal-snapshot path previously caused 100 loads/plans beyond strict preflight. After the change, two equal snapshots still perform two live snapshot reads but only one loader and one planner call. The distinct-snapshot regression expects 100 reads, 100 loads and 100 plans, plus the separate strict preflight load.
  implementation_progress: `plan_refreshes` now has a bounded two-stage per-call plan: read every typed snapshot with buffered concurrency, linearly group equal snapshots using `PartialEq`, build/plan unique groups with buffered concurrency, then clone the small typed refresh config and expand results back by original thread index. Strict preserves default-config preflight, all-planning-before-queue, first input error and zero queue on failure. Best effort builds a failed equal group once but emits per-thread failures/warnings while other groups continue. Original ordering, ThreadNotFound handling and one command per eligible thread remain.
  independent_review: Fixed reviewer returned static Pass, confirming strict atomicity, best-effort isolation, original ordering, hot-config visibility, linear grouping and the absence of cross-call state or unrelated churn.
  implementation: `plan_refreshes` now separates per-thread snapshot reads from per-snapshot config rebuild/planning, linearly groups equal typed snapshots within the current call, plans unique groups with bounded concurrency, and expands cloned small refresh configs or per-thread failures back in original input order. The obsolete per-thread `build_refresh_queue_item` path is deleted. No cross-call cache, Hash/schema change, new state or broad config refactor was introduced.
  next_action: Complete. Canonical merge, batched complete Capsule build and unattended installed-state acceptance are finished.
  validation: Owner: MCP refresh tests 7/7 pass; app-server all-target no-run and debug build pass; target rustfmt and diff check pass. Canonical main reran the full MCP refresh family 7/7 successfully. Existing macOS linker and dependency future-incompat warnings remain unrelated.
  delivery: Batched with code-health-106 in Runtime Capsule `sha256:de3460af01a699d6757f7aa7b5f408278b90c898853d4f7378d0444a2d6e6013` from canonical `8c48ccde17160b8d9a30ed9812d7550e3475a27e`; unattended restart and installed-state evidence are recorded on code-health-106 above.
  commit: code `fb9b0f13b`; canonical merge `4ba3fb36d`; completion record pending

- id: code-health-104-agent-role-loader-single-owner
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `refactor/code-health-104-agent-role-loader-single-owner`
  task_type: cross_crate_role_config_ownership_cleanup
  depends_on: canonical `e4803fd8b`; independent of code-health-71 and code-health-103 delivery
  files: `codex-rs/agent-runtime/src/role_config.rs`, `role_config_tests.rs`, `codex-rs/thread-service/src/session/events_history.rs`, `session/turn_context.rs`, and directly affected role tests
  base_commit: `e4803fd8b`
  status: canonical_merged_installed_effective
  design_intent: Give one typed owner responsibility for locating, reading and parsing an agent-role layer, so runtime config application and thread-service developer-instruction projection consume the same semantics without caching or changing refresh behavior.
  current_problem_model: `agent-runtime::apply_role_to_config_inner` uses private `load_role_layer_toml`, while thread-service history and turn-context helpers each independently repeat role resolution, built-in/config path selection, async file read, base-directory selection, role parse and developer-instruction trim/filter. The same semantic chain therefore has three owners across production paths.
  invariants: Preserve built-in roles using `codex_home` as base; custom roles using the file parent; `source_path.or(config_file)` precedence; relative-path resolution and validation; caller-specific parse/read failure degradation to None; trim and empty filtering; per-turn disk refresh visibility; all current role layer precedence and application behavior.
  prohibited_paths: No cache, watcher, schema or persisted-state addition; no role precedence/model/personality behavior change; no broad role/runtime facade; no shared protocol changes; no changing silent projection failures into user-visible errors; no touching restart, UI, Windows or unrelated test failures.
  expected_shape: Promote or add the narrowest typed loader at the existing agent-runtime or agent-roles boundary, reuse it from `apply_role_to_config` and both thread-service consumers, and leave thread-service responsible only for selecting the current role name and wrapping `AgentRoleDeveloperInstructions`. Delete the duplicate path/I/O/parse chains and avoid a new broad facade.
  regression_matrix: agent-runtime role_config full tests; thread-service built-in/custom role developer-instruction, relative-path, permissions/context and refresh cases; app-server debug build because it directly calls apply_role; relevant crate all-target compile; rustfmt/diff check; fixed reviewer Pass.
  implementation_progress: Owner selected `codex-agent-runtime::load_agent_role_layer(&Config, role_name) -> anyhow::Result<Option<AgentRoleLayer>>` because agent-runtime already owns all agent-roles/config/file dependencies and thread-service already depends on agent-runtime, so the change adds no dependency or facade. A typed wrapper exposes only trimmed non-empty developer instructions while config application consumes the raw layer. The two thread-service resolve/path/I/O/parse chains and the old private loader are deleted. Calls retain `source_path.or(config_file)`, embedded built-in content with `codex_home` base, per-call custom-file reads with role-file-parent base, relative resolution/validation, exact unknown-role application errors and thread-service `.await.ok()??` silent degradation. No cache was added.
  implementation: Added the narrow typed `codex_agent_runtime::load_agent_role_layer` owner and `AgentRoleLayer::developer_instructions` projection. Config application consumes the raw layer; thread-service now only selects a role name, adapts failure to None and wraps developer instructions. The private agent-runtime loader and both thread-service resolve/path/I/O/parse chains are deleted. Five target files changed; no cache, state, schema, new dependency or facade was added.
  independent_review: Fixed reviewer returned final Pass after requiring the custom-base regression to use a nested role directory distinct from `codex_home`; it confirmed base-directory, failure adaptation, reload and precedence behavior.
  next_action: Complete. Canonical merge, batched complete Capsule build and unattended installed-state acceptance are finished.
  validation: Owner: rustfmt and diff check pass; agent-runtime role_config 21/21 passes; agent-runtime and thread-service all-target checks pass; app-server debug build passes. Thread-service role filter has 6/7 passes; the sole failure `built_tools_include_custom_agent_roles_in_spawn_agent_schema` independently reproduces because the spawn schema lacks an agent_type description before reaching the loader path. Canonical main reran agent-runtime role_config 21/21 successfully.
  delivery: Batched with code-health-103 in schema-v2 Runtime Capsule `sha256:16294a1fce7e1dba715ec27f67dc091e09bed769fb9a34400e8939aa406d8b5f`, 293 verified entries, built from canonical completion `d88c15557320c40900d3169fa99470e101d0e0cb`. Exact `/self` request `call_81bb3d4d20344f13bab919861d47f6e0` completed unattended: durable intent is consumed/completed with sealed prepare and `committed_active` proof for activation `45631d30-a5b2-48bc-a84e-9409af03eccb`. Source launch `32758-1792854912957` on `sha256:3f92dd5d...17f7` transitioned to launch `32758-1792857026050`; commit revision `335373`, verified control revision `335387`. Selected, committed and externalCurrent match the new release; externalPrevious is the source release. Payload PID/PGID `46245` and app-server PID `46259` run from the new artifact. Deep strict codesign passes; signature is ad-hoc identifier `com.openai.root-worker-prototype.runtime.dev`. Goal/thread remain active; existing degraded supervision evidence was not mutated.
  commit: code `da22e665e`; canonical merge `b44a796c2`; completion record pending

- id: code-health-103-app-server-conversation-summary-test-island
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `refactor/code-health-103-app-server-conversation-summary-test-island`
  task_type: app_server_test_only_legacy_projection_cleanup
  depends_on: canonical `a2c38548b`; independent of code-health-71
  files: `codex-rs/app-server/src/request_processors.rs`, `request_processors/thread_summary.rs`, `request_processors/thread_summary_tests.rs`, `request_processors/thread_processor/support.rs`, `request_processors/thread_processor_tests.rs`, and only directly affected current-owner tests
  base_commit: `a2c38548b`
  status: canonical_merged_installed_effective
  design_intent: Delete the app-server-local `ConversationSummary` intermediate projection that production stopped using after list/read ownership moved to `StoredThread`/`ThreadStore` and the current protocol `Thread` projection, while preserving valuable metadata assertions at their real current owner.
  current_problem_model: `ConversationGitInfo`, `ConversationSummary`, rollout-summary readers/converters and three legacy StoredThread/state-DB/metadata builders are now compiled only under `cfg(test)` and call one another as a self-contained test island. Production listing/read paths use current `StoredThread` and `thread_from_stored_thread` ownership. The old island survived the obsolete thread-read surface removal and now tests a retired ownership layer rather than production behavior.
  invariants: Current list/read/resume behavior, updated-at precision, git metadata, fallback provider, agent identity/path projection and spawn-agent metadata behavior remain unchanged. Production `with_thread_spawn_agent_metadata` and thread-started notification helpers remain.
  prohibited_paths: No deleting contract assertions without proving equivalent current-owner coverage, no broad ThreadStore/list/read refactor, no protocol/schema change, no changing persisted data or runtime semantics, no touching restart/Launcher, UI, Windows or unrelated generated drift.
  expected_shape: Remove the legacy DTO, builders, rollout reader/converter, test-only re-export and tests that only validate that retired intermediate. Move any missing high-value assertions directly onto `thread_from_stored_thread` or existing current listing/resume integration tests. Keep the diff deletion-heavy and avoid replacement abstractions.
  regression_matrix: Exact current projection tests for updated-at/git/provider/agent identity and path; retained `with_thread_spawn_agent_metadata` tests; `request_processors::thread_processor_tests`; app-server `thread_metadata_update` integration family; app-server debug build; app-server all-target or workspace all-target as practical; rustfmt/diff check; fixed reviewer Pass.
  implementation_progress: Full-workspace exact-symbol searches prove `ConversationSummary`, `ConversationGitInfo`, the rollout summary reader/converter, three summary builders and their extract/map helpers have no production consumer and only call one another under `cfg(test)`. The current diff spans five app-server files at approximately +20/-651 with no replacement abstraction, and all removed legacy symbols now have zero matches. Timestamp projection, empty-provider fallback and git metadata assertions moved to `thread_from_stored_thread_projects_timestamps_provider_and_git_metadata`; existing current-owner tests retain agent identity/path and spawn metadata coverage, while production spawn/thread-started helpers remain.
  implementation: Deleted the two legacy DTOs, rollout summary reader/converter, three legacy summary builders, test-only re-export and tests that only proved the retired intermediate. Exact legacy symbols now have zero app-server matches. Timestamp, empty-provider fallback and git metadata assertions moved directly to `thread_from_stored_thread`; current agent path/role/nickname, list/read/resume and spawn metadata coverage remains with existing current-owner tests. Production spawn/thread-started helpers remain. Final diff is five target files at +21/-658 with no replacement abstraction.
  independent_review: Fixed reviewer `/self/owner_dev/reviewer` returned final Pass after one mechanical retained-test rename and validation-period import/Cargo.lock cleanup reviews. It found no missing contract coverage or production-helper deletion.
  next_action: Complete. Canonical merge, batched complete Capsule build and unattended installed-state acceptance are finished.
  validation: Owner: current projection focused test passes; current thread processor family has 77 passes with two independently reproduced pre-existing turn-reconstruction failures; exact metadata/list tests pass; app-server debug build and all-target no-run pass; changed-file rustfmt and diff check pass. The broader thread_metadata_update family has seven passes and one pre-existing ephemeral-thread rejection failure, while this tranche's resumed metadata test passes independently. Canonical main reran the exact current projection test successfully. Full crate fmt remains baseline-blocked by unrelated formatting drift.
  delivery: Batched with code-health-104 in Runtime Capsule `sha256:16294a1fce7e1dba715ec27f67dc091e09bed769fb9a34400e8939aa406d8b5f` from canonical `d88c15557320c40900d3169fa99470e101d0e0cb`; unattended restart and installed-state evidence are recorded on code-health-104 above.
  commit: code `1694e84ef`; canonical merge `488aaa51f`; completion record pending

- id: code-health-102-runtime-restart-auto-execution
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `fix/code-health-102-runtime-restart-auto-execution`
  task_type: launcher_runtime_handoff_bugfix
  depends_on: canonical `eaa1c6e93`; independent of code-health-71
  files: `codex-rs/tool-service/src/domains/host_lifecycle.rs`, host lifecycle runtime implementations, `apps/root-worker-prototype/electron/` restart/Launcher handoff code, and directly affected recovery/progress tests
  base_commit: `eaa1c6e932c8ec3ad469a058ad56bdde183e4f05`
  status: canonical_merged_installed_effective
  design_intent: Make an accepted exact-`/self` `request_runtime_restart` reliably execute one complete Runtime Capsule restart without requiring the user to manually restart the app, while preserving durable intent, Launcher commit proof and requester recovery.
  current_problem_model: For code-health-101, PM built candidate `sha256:42ff393b...ad8ed99` and called `request_runtime_restart` (`call_d327bec0a74e4796b5afa328c0fd28e0`). The tool terminated the model turn as accepted, but automatic activation did not complete; only after the user manually restarted did Launcher report `committed_active` and run the expected release. Owner confirmed two linked ownership gaps in source. First, app-server emits a one-way `client/relaunch/requested` notification and returns accepted as soon as it is placed in the in-memory outgoing queue; Electron only later runs `store.accept()`, takes executor ownership and persists expected candidate identity, with no acknowledgement channel back to app-server. Second, `client/lifecycle/shutdown` only prepares and returns a sealed receipt; it does not make app-server exit, while Electron passed `sendTerminate: false` and waited for the child to exit itself. Accepted therefore proved enqueue rather than durable handoff, and even a successful sealed handoff left nobody owning the child termination required to reach Electron exit 75. Existing degraded supervision is not the cause shown by this timeline.
  invariants: There is still exactly one complete Capsule restart semantic; no hot/in-place swap; intent and expected activation/release identities are durable before old generation exit; old-generation cooperative shutdown and Launcher selection/commit proof remain authoritative; requester/participant recovery remains idempotent; source workspace absence returns typed unsupported; exact `/self` authorization remains.
  prohibited_paths: No requiring user click/manual restart, no claiming success from accepted delivery alone, no restarting only app-server/renderer, no mutating signed app bundle, no bypassing Launcher verification, no sleep/poll loop inside the model tool, no disabling FinishTurn before a durable handoff exists, and no weakening cleanup/identity/fallback gates.
  expected_shape: Reuse the existing app-server server-request/typed-response infrastructure to narrow the one-way notification into a Host request. The existing Electron controller should acknowledge only after expected activation/release/source-generation identity is durable and that Host owns the execution promise; unsupported/failed paths return typed non-accepted results. After the durable prepare receipt, Electron explicitly terminates its owned app-server child, retaining the bounded kill fallback, so the existing Electron exit-75 and Launcher chain actually runs. Remove the unrelated ordinary `app.relaunch` fallback. Preserve the existing arm, Launcher verification/commit/fallback and recovery paths without adding durable fields or a parallel state machine. Preserve the terminal tool turn and recovery prompt only after the acknowledgement barrier. Add fault-injection tests for accepted-but-not-yet-executing, listener delivery, executor failure, duplicate requests, child termination and recovery proof.
  regression_matrix: Host lifecycle tool accepted/unsupported/failed; exact `/self` auth; Electron restart request-to-exit path; durable intent before exit; candidate identity and Launcher committed receipt; duplicate/idempotent request; failure/fallback/recovery; existing bootstrapRuntimeRecovery/threadAutoResume/runtimeRestartProgress suites; app-server debug build; renderer/Electron tests; workspace all-target; full Capsule build; one real unattended `request_runtime_restart` proving old/new launch IDs and release commit without user action; rustfmt/diff check; fixed reviewer Pass.
  history_and_ownership: The failed code-health-101 request did reach Electron, durably record the selected activation/release/source generation and complete sealed app-server prepare. The actual automatic-execution break was after prepare: `client/lifecycle/shutdown` only prepared threads and returned a response, while Electron called `stopChildProcess(sendTerminate=false)` and waited for app-server to exit without any owner triggering that exit. Independently, app-server treated enqueueing a one-way Host notification as accepted, so tool-service could FinishTurn before durable Host ownership existed.
  implementation: `client/relaunch/requested` is now a typed app-server ServerRequest/Response. The Host returns accepted only after the restart intent and complete expected candidate identity are durable and the current Electron controller owns the executor; invalid, rejected, disconnected, unsupported and accepted-without-restarting responses remain model-visible failures. Duplicate/coalesced requests share the in-flight durable handoff. After Launcher arm and sealed prepare receipt persistence, Electron explicitly stops its owned app-server child with SIGTERM and the existing bounded SIGKILL fallback, then exits 75 for the supervising Launcher. The ordinary `app.relaunch()/exit(0)` fallback is removed; missing source candidate production is typed unsupported. The obsolete single-connection fire-and-forget notification helper and old notification schema are deleted; non-Electron exec/TUI consumers explicitly reject or classify the Host-only request.
  independent_review: Fixed reviewer `/self/owner_dev/reviewer` returned Pass on the source diff, a second Pass after duplicate/disconnect/schema coverage, and a final Pass after validating the typed JSON-RPC error projection, obsolete notification-helper deletion and mechanical exec/TUI unsupported exhaustive-match additions.
  next_action: Complete. Canonical merge, validation, complete Capsule build and real unattended restart acceptance are finished.
  validation: Owner checkout: Electron appLifecycle/appServerClient/runtimeRestartIntent suites pass; focused app-server host lifecycle 12/12; focused tool-service host lifecycle 7/7; debug app-server build and workspace all-target check pass. Canonical main reran the same three Electron suites and both Rust focused families successfully before release construction. Protocol fixture comparison remains baseline-blocked solely by pre-existing unvendored BrowserAnnotation/WebSearch generator drift deliberately excluded from this tranche; relaunch JSON/TypeScript/bundle fixtures were generated and independently reviewed for consistency. Changed-file rustfmt and `git diff --check` pass.
  delivery: Canonical merge `9e53bf0d1` produced schema-v2 Runtime Capsule `sha256:3f92dd5dd9b17ae9ed9588285a15bc10a8b287b64fb1b78d1a299be6ccef17f7` with 293 verified entries from source commit `9e53bf0d19022c6020bb9091cfd9e6ed9bf91b68`. PM submitted exact `/self` restart request `call_99be11e4a18e484f83c4c807f2495bce` and did not perform or request any manual restart. The durable intent record is consumed/completed with sealed prepare and authoritative `committed_active` proof for activation `a5cb90c4-fa6c-4b46-8527-646cca343591`: source launch `32758-1792852859287` on release `sha256:42ff393b...ad8ed99` automatically transitioned to launch `32758-1792854912957` on the expected release, committed at control revision `335026`. Current control revision was `335037` at verification; selected, committed and externalCurrent all match the expected release, externalPrevious is the source release, and the active phase is running. Payload PID/PGID `39334` and app-server PID `39339` execute from the new artifact root. Deep strict codesign passes; signature remains ad-hoc with identifier `com.openai.root-worker-prototype.runtime.dev`. The existing supervision state remains degraded because of historical cleanup evidence and was not mutated. The active goal and requester thread survived the automatic restart.
  commit: code `87da4a96c`; owner progress `7fdeb9305`; canonical merge `9e53bf0d1`; installed completion record pending

- id: code-health-101-tree-resume-completed-message-projection
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `fix/code-health-101-tree-resume-completed-message-projection`
  task_type: runtime_restore_projection_bugfix
  depends_on: canonical `c3ae78f9780df59047624d4bd564357021d65c63`; independent of code-health-71
  files: `codex-rs/thread-service/src/agent/control.rs`, `codex-rs/thread-service/src/agent/control_tests.rs`, `codex-rs/agent-runtime/src/control_plan.rs`, `codex-rs/agent-runtime/src/lib.rs`, `codex-rs/tool-service/src/planning/tool_specs/multi_agents.rs`, and `codex-rs/tool-service/src/planning/tool_specs/multi_agents_tests.rs`
  base_commit: `c3ae78f9780df59047624d4bd564357021d65c63`
  status: canonical_merged_installed_effective
  design_intent: Preserve the authoritative persisted completed child message through tree resume and list projection, so direct lifecycle reads and `list_agents` expose the same final status snapshot.
  current_problem_model: `tree_resume_restores_completed_child_status_for_parent_wait_child` proved direct `normalized_thread_lifecycle(worker)` returned `Completed(Some("done"))` and parent wait-child liveness was correct after rollout restore, while `list_agents` returned `Completed(None)`. `list_agent_directory -> listed_thread_lifecycle -> normalized_thread_lifecycle` already carried the rich typed final; the sole loss was the final list DTO call to `lightweight_lifecycle_status`, which deliberately rebuilt Completed with a null message. The list schema independently encoded that obsolete lightweight contract.
  invariants: Completed/Errored/Shutdown precedence, subscription and Interrupted liveness semantics from code-health-94 remain unchanged; list ordering/path resolution and parent wait-child behavior remain unchanged; final message provenance must come from typed persisted/live status, not raw rollout text guessing or UI markers.
  prohibited_paths: No weakening expected message to None, no hard-coded fallback text, no parsing assistant display history for completion, no tool/provider/test-name special case, no making Interrupted terminal, no broad list/runtime registry refactor, and no bundling unrelated app-server failures.
  expected_shape: Trace the exact direct lifecycle and list snapshot call chains, identify where a richer final status is replaced by `Completed(None)` or a message-less fallback, and preserve the same typed authoritative fact at the narrow generic projection boundary. If the test fixture is constructing an impossible mixed snapshot, prove that before changing tests.
  regression_matrix: Exact tree-resume test; cold and live completed children with/without messages; authoritative final versus subscriptions/active-turn overlays; parent wait-child completion; list/filter/path behavior; full thread-service agent control tests or focused restore/list families; codex-agent-runtime full tests; thread-service all-target; app-server debug build; workspace all-target; rustfmt/diff check; fixed reviewer Pass.
  history_and_ownership: Commit `ab82879ff4` introduced the list/read detail split and the lightweight completed projection. Before this tranche, normalized lifecycle and directory assembly owned the authoritative message, but list DTO assembly and its schema independently erased it. After this tranche, the directory's typed lifecycle is the single list fact; read and list share the same completed final while `lastTaskMessage` remains read-only.
  implementation: `list_agents` now moves `AgentDirectoryEntry.lifecycle_status` directly into `ListedAgent`; the message-stripping helper and public re-export are deleted; list output schema reuses the complete lifecycle schema. Serialization and thread-service assertions cover Completed with and without a message, live external listing, cold persisted restore, exact tree resume, and source-specific persisted message provenance. No restore, wait-child, registry, path/filter/order or lifecycle precedence logic changed.
  independent_review: Fixed reviewer `/self/owner_dev/reviewer` returned Pass on the production/schema/test diff and a second Pass after validation corrected one fixture expectation from generic `"done"` to its actual typed persisted value `"old done"`. The reviewer confirmed code-health-94 precedence, wire/schema consistency, complete helper removal and no unrelated churn.
  next_action: Complete. Canonical merge, validation, full Capsule build and installed-state verification are finished.
  validation: Owner checkout: exact tree-resume passed 1/1; cold persisted list restore 2/2; live external list 1/1; source-specific persisted final owner 1/1 after correcting the assertion to the fixture's actual `"old done"` message; schema test 1/1; full `codex-agent-runtime` 97/97. `thread-service --all-targets`, debug app-server build and workspace all-target check passed. Canonical main: exact tree-resume, full codex-agent-runtime 97/97 and app-server debug build pass. The full 173-test agent-control family remains baseline-blocked by an independently reproducible stack overflow in `delete_agent_subtree_removes_live_and_persisted_directory_facts`; all target restore/list tests pass. A disk-full compile interruption occurred before owner test execution; PM removed only canonical Cargo debug incremental cache, restoring 41 GiB, and no source/artifact/user files were deleted.
  delivery: Canonical merge `3402cf8fb` produced schema-v2 Runtime Capsule `sha256:42ff393ba38b0ac86c7cdd725a456613b5e25679e61a34079a131ed05ad8ed99` with 293 entries; build reported source commit `3402cf8fb1cdc388667891ea6fa5702994d66778`. PM submitted restart request `call_d327bec0a74e4796b5afa328c0fd28e0`; the request did not autonomously complete activation, and the user manually restarted the Runtime. After that manual restart Launcher reported `committed_active`. Control revision `334455` has matching externalCurrent/active selection, previous `sha256:d4c89df...1730b5`, running payload PID/PGID `32761` and app-server PID `32770` from the new artifact root; pendingSelection and lastFailure are null. Deep strict codesign passes; signature is ad-hoc with identifier `com.openai.root-worker-prototype.runtime.dev`. Goal/thread remained active. Existing degraded supervision evidence, including historical PGID 6675/PID 81647 and an old PGID 5771 untracked process, remains independent and was not mutated.
  commit: code `1330d2fa5`; owner completion `73adbe972`; handoff `2027d6151`; canonical merge `3402cf8fb`; installed completion record pending

- id: code-health-100-cli-doctor-report-doc-owner
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `refactor/code-health-100-cli-doctor-report-doc-owner`
  task_type: cli_documentation_ownership_cleanup
  depends_on: canonical `825cd8817`; independent of code-health-71
  files: `codex-rs/cli/src/doctor.rs`, `codex-rs/cli/src/doctor_parts/report_types.rs`, and directly affected doctor tests only
  base_commit: `825cd8817ab1c7c245720a82aab249d94dd476fe`
  status: canonical_merged_complete
  design_intent: Attach the diagnostic-report options documentation to the type it describes after the doctor module split, or remove it only if the real type already owns equivalent documentation.
  current_problem_model: Workspace all-target reports an unused doc comment at `doctor.rs:130`; the comment describes local diagnostic report options but now precedes `include!("doctor_parts/report_types.rs")`, and rustdoc does not attach documentation to items expanded by this macro position. Blame shows the comment predates split `dbb995ef036`.
  invariants: Doctor CLI flags, summary/detail defaults, report schema, clap help, JSON/human output and module inclusion order remain unchanged.
  prohibited_paths: No converting `///` to `//` merely to silence lint, warning suppression, public API/CLI text changes without evidence, include/module refactor, broad docs rewrite, or TUI changes.
  expected_shape: Identify the exact report-options type in `report_types.rs` and its current docs/history. Move the orphaned wording to that type if still accurate and absent; otherwise delete only proven duplicate/stale wording. Keep the diff documentation-only.
  regression_matrix: Exact rustdoc ownership/history inventory; codex-cli all-target; focused doctor help/report/summary tests; full doctor test family; workspace all-target with zero project warnings aside from dependency future-incompat notice; rustfmt/diff check; fixed reviewer Pass.
  history_and_ownership: `9798eb377a4` introduced the wording directly on `DoctorCommand`, the exact Clap options type controlling JSON, summary/detail, list expansion, color and ASCII rendering. Split `dbb995ef036` moved that type into `doctor_parts/report_types.rs` but left its leading documentation before the new `include!`, where rustdoc cannot attach it to the expanded item. `report_types.rs` contains field docs and report/schema docs but no equivalent type-level options contract, so the text is not duplicate.
  implementation: Moved the four original doc-comment lines unchanged from the orphaned include position to immediately precede `DoctorCommand`. Because Clap derives command metadata from type docs, explicitly set `about = None` and `long_about = None` to preserve the pre-change metadata, with a focused regression test asserting both remain absent. No field, flag/help text, default, schema or include order changed.
  independent_review: Fixed reviewer first found that a direct doc move would implicitly populate Clap `about`/`long_about` and violate help/schema stability. Owner added explicit metadata resets and the focused regression; the same reviewer re-reviewed Pass with no remaining findings, confirming nested doctor help remains owned by the enum variant and field flags/help/defaults are unchanged.
  next_action: Complete. Canonical merge and validation are finished; documentation/metadata-guard cleanup requires no Capsule.
  validation: Owner checkout: exact Clap metadata test passes 1/1; focused human report/summary tests pass 8/8, JSON report 1/1, and full doctor family 58/58. `codex-cli --all-targets` and workspace all-target checks pass. Canonical main: exact metadata, codex-cli all-target and workspace all-target pass; workspace emits zero project warnings and only the dependency future-incompatibility notice. Changed-file rustfmt and `git diff --check` pass.
  commit: code `18b8da152`; owner completion `4f213498a`; canonical merge `288ac71bd`; completion record pending

- id: code-health-99-tui-padded-emoji-conditional-owner
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `refactor/code-health-99-tui-padded-emoji-conditional-owner`
  task_type: frontend_conditional_ownership_cleanup
  depends_on: canonical `05b834521`; independent of code-health-71
  files: `codex-rs/tui/src/history_cell/session.rs`, `codex-rs/tui/src/history_cell/notices.rs`, `codex-rs/tui/src/history_cell/mod.rs`, `codex-rs/tui/src/update_prompt.rs`, and directly affected rendering tests only
  base_commit: `05b834521db0cf314e29ed23fd80e6a527b79261`
  status: canonical_merged_complete
  design_intent: Give `padded_emoji` an accurate conditional owner that reflects its real release/update-notice use without retaining an apparently dead debug helper or duplicating formatting logic.
  current_problem_model: Debug workspace all-target reports `history_cell/session.rs::padded_emoji` dead. Exact search finds calls from `history_cell/notices.rs::UpdateAvailableHistoryCell` and `update_prompt.rs`; the latter module is `cfg(not(debug_assertions))`, while the former type/impl are allowed dead under debug. The lint therefore reflects conditional reachability, not an obvious zero-consumer helper.
  invariants: Release update prompt and update-history notice continue rendering the emoji plus U+200A hair space exactly; debug/release module availability, notice behavior and public crate surface remain unchanged except for a narrower truthful internal ownership boundary.
  prohibited_paths: No deletion of release behavior, dummy debug call/test solely to mark use, blanket warning suppression, changing whitespace/emoji rendering, duplicating the helper, broad history-cell reorganization, or bundling CLI doctor.
  expected_shape: Audit cfg expansion and history for both consumers. Prefer moving/narrowing the helper to the smallest module/boundary shared by real consumers or aligning conditional compilation of owner and consumers; use a narrow cfg-aware lint allowance only if structural ownership cannot express the existing contract, with evidence.
  regression_matrix: Debug and release codex-tui all-target checks; focused update notice/prompt rendering tests or exact snapshot/string coverage; workspace all-target target-warning disappearance; full relevant history/update tests subject to known stack-overflow baseline; rustfmt/diff check; fixed reviewer Pass.
  history_and_ownership: `e6a7368810` split history cells and placed `padded_emoji` in the generic `session` module while both real consumers remained update-notice surfaces. In debug builds, `update_prompt` is compiled out and `UpdateAvailableHistoryCell` deliberately remains available under narrow dead-code allowances, so its trait body does not make the generic helper live. A later non-ancestor upstream cleanup (`221a341029`) avoided the warning by duplicating the U+200A literal, which is explicitly not acceptable here. Before ownership is a generic session helper with no debug live root; after ownership is the update-notice module shared through the unchanged `crate::history_cell::padded_emoji` path, with the same narrow debug allowance as the deliberately available update notice.
  implementation: Moved the unchanged `format!("{emoji}\u{200A}")` helper and documentation from `history_cell/session.rs` to `history_cell/notices.rs`; no call site or module export path changed. Added a real update-notice rendering assertion that checks the exact `✨` plus U+200A sequence rather than a dummy helper call.
  independent_review: Fixed reviewer `/self/owner_dev/reviewer` returned Pass with no findings. Review confirmed the helper-level debug allowance is narrower than module/re-export suppression, cfg-gating the helper would break the deliberately available debug notice, the wildcard re-export and crate path are unchanged, both release consumers remain, and the new test exercises the real notice render path.
  next_action: Complete. Canonical merge and validation are finished. The helper body and release call sites are byte-for-byte unchanged, and codex-tui is not part of the Desktop Runtime Capsule payload, so no Capsule delivery is required.
  validation: Owner checkout: debug exact notice rendering passes 1/1 and the full history-cell family passes 93/93. Debug and release `codex-tui --all-targets` checks pass. Workspace all-target passes with only the explicitly out-of-scope CLI doctor doc-comment warning; the `padded_emoji` warning is gone. The release update-prompt snapshot executes but fails on an independent environment-sensitive npm command (`@openai/codex@latest` expected versus `@openai/codex` actual); its generated snapshot preserves the exact `  ✨` plus U+200A line. Canonical main: exact render, codex-tui all-target and workspace all-target pass, with only CLI doctor warning remaining. Changed-file rustfmt and `git diff --check` pass.
  commit: code `f74b66728`; owner completion `88617465f`; canonical merge `23a3a92c8`; completion record pending

- id: code-health-98-tui-test-config-builder-import-owners
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `refactor/code-health-98-tui-test-config-builder-import-owners`
  task_type: frontend_test_import_ownership_cleanup
  depends_on: canonical `eddf765e4`; independent of code-health-71
  files: the eight TUI test scopes currently warning on `crate::legacy_core::config::ConfigBuilder`: `tui/src/app/tests.rs`, `tui/src/app_server_session.rs`, `tui/src/chatwidget/tests.rs`, `tui/src/history_cell/tests.rs`, `tui/src/onboarding/auth.rs`, `tui/src/status/helpers.rs`, `tui/src/status/tests.rs`, and `tui/src/lib.rs`
  base_commit: `eddf765e4409f18f6f4bf26e6fcb068cbe8eac99`
  status: canonical_merged_complete
  design_intent: Remove stale explicit `ConfigBuilder` ownership from TUI test scopes whose fixtures now obtain configuration through other builders/helpers, while preserving all test setup and TUI behavior.
  current_problem_model: Workspace all-target passes but reports eight unused imports of the same legacy-core `ConfigBuilder` path across TUI test modules or inline test scopes. They may share migration residue, but each scope must be checked for cfg-gated, macro-expanded or qualified uses before deletion.
  invariants: All TUI test fixtures, config defaults/overrides, onboarding/session/status/chat/history behavior and production imports remain unchanged; only imports with no real consumer are removed.
  prohibited_paths: No `cargo fix`, warning suppression, dummy use, production refactor, fixture/assertion rewrite, broad import sorting, mass formatting, or bundling `padded_emoji`/CLI doctor warnings.
  expected_shape: Audit exact/qualified uses and introduction history per scope, delete only proven zero-consumer imports, and preserve any import that has conditional ownership with focused evidence.
  regression_matrix: Eight-scope ownership inventory; codex-tui all-target; focused tests for each affected module family with nonzero execution; full codex-tui tests if feasible, otherwise explicit baseline isolation; workspace all-target proving all eight target warnings absent; target rustfmt/diff check; fixed reviewer Pass.
  history_and_ownership: All eight imports originated before the current fixture path (the split/move history includes `66e13efd9c`, `2af4f15479`, and `e6a7368810`). Commit `0a9d202907` migrated affected config construction from `ConfigBuilder::default()` to the crate-owned `config_builder()` helper but left the test-scope imports behind. Exact symbol scans found no direct, qualified, cfg-gated, included, or macro-expanded `ConfigBuilder` consumer in any of the eight scopes. `app_server_session`, `history_cell`, `onboarding/auth`, `status/helpers`, and `status/tests` call `crate::config_builder()`; `lib.rs` tests call the parent helper through `use super::*`; `app/tests` and `chatwidget/tests` retain no builder consumer. The production `lib.rs` import remains the sole owner of the helper's return type and `ConfigBuilder::default()` implementation.
  implementation: Removed only the eight stale test-scope `crate::legacy_core::config::ConfigBuilder` imports. No fixture, assertion, cfg, macro, production import, import ordering, or behavior changed.
  independent_review: Fixed reviewer `/self/owner_dev/reviewer` returned Pass with no findings. Review explicitly checked chatwidget child modules for hidden `pub(super)` re-export consumers, cfg/include/macro paths, preservation of the production `lib.rs` owner, and progress evidence accuracy.
  next_action: Complete. Canonical merge and validation are finished; test-only cleanup requires no Runtime Capsule.
  validation: Owner checkout focused module families passed: app-server-session 19/19, chatwidget 586/586, history-cell 92/92, onboarding auth 11/11, status helpers 4/4, status 41/41, and a direct `lib.rs` test 1/1. The app family selected 132 tests and ran at least 50 successfully before the existing `app::tests::interrupt_without_active_turn_is_treated_as_handled` stack-overflowed; the exact test reproduces alone with SIGABRT, so full codex-tui is isolated as baseline-infeasible rather than attributed to this import-only diff. Owner and canonical `cargo check -p codex-tui --all-targets --locked` and workspace all-target locked checks pass; canonical warning inventory contains only the explicitly out-of-scope `padded_emoji` and CLI doctor warnings, proving all eight target warnings are gone. Target package rustfmt check is blocked by pre-existing import-order diffs in unchanged TUI files; no mass formatting was applied. `git diff --check` passes.
  commit: code `4e990d52e`; owner completion `c83560574`; canonical merge `dbac212e0`; completion record pending

- id: code-health-97-agent-role-session-layer-ownership
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `fix/code-health-97-agent-role-session-layer-ownership`
  task_type: runtime_config_precedence_bugfix
  depends_on: canonical/staging `41513f722`; independent of code-health-71
  files: `codex-rs/agent-runtime/src/role_config.rs`, `codex-rs/agent-runtime/src/role_config_tests.rs`, and only directly affected config-layer helpers/tests
  base_commit: `41513f722`
  status: canonical_merged_installed_effective
  design_intent: Restore one authoritative session-flag owner per effective key when applying a role at session precedence, while preserving the role's precedence over existing caller flags and the documented sticky profile/provider semantics.
  current_problem_model: The failure combined a necessary third SessionFlags layer with real duplicate key ownership. Low-to-high inventory was caller CLI `{model=cli-model}`, runtime snapshot `{model=cli-model, approval_policy=on-request, approvals_reviewer=user, personality=pragmatic}`, and role `{model=role-model, developer_instructions=Stay focused}`. The runtime layer is needed for caller mutations/update_settings, but must not copy fields the role explicitly owns.
  invariants: Role values override pre-existing session flags for the same key; unrelated caller session flags remain effective; current profile/model provider remain sticky unless the role explicitly overrides the documented selectors; role application remains deterministic and does not mutate persisted project/user layers; empty roles remain no-ops.
  prohibited_paths: No changing only the expected count without proving all effective layer owners; no flattening all session flags and losing source/precedence; no special-case by test name, role name or individual config key; no weakening value assertions; no broad config-stack redesign; no bundling lifecycle/list projection failures.
  expected_shape: Inventory the before/after layer stack including each SessionFlags entry and effective values, audit builder/role history, then fix the narrowest ownership boundary. If three layers are semantically required, replace the brittle count with explicit source/value ownership assertions only with proof; if one layer is duplicate or stale, eliminate it at the generic role/config-layer assembly boundary.
  regression_matrix: Exact failing test; repeated role application/idempotency where supported; same-key override and unrelated-key preservation; explicit profile/provider override and sticky fallback cases; empty role no-op; full agent-runtime tests; agent-runtime all-target; affected config-service tests if helper behavior changes; app-server debug build for production runtime changes; workspace all-target; rustfmt/diff check; fixed reviewer Pass.
  history_and_ownership: `6b6d16abf0` established role insertion at SessionFlags precedence. `f9444cc6e7` added the runtime snapshot so role load preserves direct session mutations and update_settings overlays; its thread-service coverage proves that layer is semantically required. The drift came from serializing all runtime fields even when the role already owned a field, while the old test reduced ownership to a brittle layer-count delta.
  implementation: `session_runtime_layer` now reuses `role_preserves_field` and serializes only fields not owned by the role through a top-level key, explicit profile selector, or active-profile edit. Caller CLI and role layers remain ordered; unrelated runtime approval/reviewer/personality values remain in the runtime layer. Tests assert concrete low-to-high key/value ownership and ensure active-profile `model_reasoning_effort` has exactly one top-level SessionFlags owner.
  independent_review: Fixed reviewer `/self/owner_dev/reviewer` returned Pass on the production change and ownership matrix. A non-blocking request for active-profile provenance coverage was added and the same reviewer re-reviewed it Pass with no new findings.
  next_action: Complete. Canonical merge, full Runtime Capsule build, restart and installed identity verification are finished.
  validation: Owner checkout: exact former failure passes; all role-config tests pass 19/19, covering same-key override, unrelated-key preservation, sticky and explicit profile/provider cases, active-profile edit and empty-role no-op. Full agent-runtime passes 97/97; agent-runtime all-target locked check passes; app-server debug build passes. Workspace all-target locked check passes with only independent existing TUI/CLI warnings. Target rustfmt and `git diff --check` pass. Canonical main: exact test passes 1/1, full codex-agent-runtime passes 97/97 and app-server debug build passes. Initial PM commands using nonexistent package shorthand `agent-runtime` failed package selection before compilation; reruns with authoritative package name `codex-agent-runtime` pass.
  delivery: Canonical merge `f6b0b909f` produced schema-v2 Runtime Capsule `sha256:d4c89df93fa522a9672b20ae93e8d04fc5ecca79743c1e6f035e9ce6421730b5` with 293 entries; build reported source commit `f6b0b909f9341bb7f3fc21975edd18c9a7bb9caf`. Restart request `call_89a855b01fd747cd8f82257c9bec7e25` returned `committed_active`. Control revision `331699` has the new release as externalCurrent and active launch selection, previous `sha256:037fb6f...2a1`, running payload PID/PGID `5771` and app-server PID `5776` from the new artifact root; pendingSelection and lastFailure are null. Deep strict codesign passes; signature is ad-hoc with identifier `com.openai.root-worker-prototype.runtime.dev`. Goal/thread remained active across restart. Existing degraded supervision evidence for historical PGID 6675/PID 81647 remains independent and was not mutated.
  commit: code `2a68e748e`; owner completion `6b1289091`; canonical merge `f6b0b909f`; installed completion record pending

- id: code-health-96-memories-extension-tool-name-owner
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `fix/code-health-96-memories-extension-tool-name-owner`
  task_type: backend_test_contract_ownership_audit
  depends_on: canonical/staging `8e9026ed1`; independent of code-health-71
  files: `codex-rs/ext/memories/src/tests.rs` and directly affected memories-extension tool registration/name tests only
  base_commit: `8e9026ed1`
  status: canonical_merged_complete
  design_intent: Reconcile the unused `memory_service::memory_extension_tool_name` test import with the current memory-extension registration contract: restore a narrowly missing name assertion if this test module is its intended owner, otherwise delete a proven stale import.
  current_problem_model: Workspace all-target warned that `memory_extension_tool_name` was unused in `ext/memories/src/tests.rs`. History and coverage show it was migration residue: the module deliberately retained an independent local name constructor while production owns the imported helper.
  invariants: Registered memory tool names, schemas, handlers, ordering, public API and production behavior remain unchanged unless a real current regression is first demonstrated and split for separate handling.
  prohibited_paths: No warning suppression, dummy read, assertion weakening, production behavior change to satisfy a stale test, speculative abstraction, broad memories refactor, or bundling TUI/CLI/agent-runtime warnings.
  expected_shape: Audit declaration/call sites, test history, neighboring registration/schema/name coverage and generated/provider-visible contract. Prefer deleting the import if exact-name ownership already exists elsewhere; add only the smallest faithful assertion if history proves this module lost that ownership.
  regression_matrix: Exact symbol/history/coverage inventory; focused memories-extension tests including any affected name/schema cases; crate all-target and full tests; workspace all-target proving the target warning absent; target rustfmt; `git diff --check`; fixed reviewer `/self/owner_dev/reviewer` Pass.
  history_and_ownership: `3602a14ef4` moved memory tools into memory-service and bulk-imported constants, backend, tool factory and `memory_extension_tool_name`, while retaining the pre-existing local `memory_tool_name`; the imported helper had no consumer from introduction. Production `ListTool`, `ReadTool` and `SearchTool` remain the helper's real owners. The extension test independently constructs expected `ToolName` values, so using the production helper there would weaken drift detection.
  implementation: Deleted only the stale `memory_extension_tool_name` import. Exact namespace/local-name/order assertions, registration lookup, read/search schema paths, handlers, production code and public API are unchanged.
  independent_review: Fixed reviewer `/self/owner_dev/reviewer` returned Pass with no blocking findings, confirmed the import was stale from introduction, and agreed no replacement assertion is needed because current independent coverage is stronger.
  next_action: Complete. Canonical merge and canonical validation are finished; this test-import-only cleanup requires no Runtime Capsule.
  validation: Owner checkout: focused `tools_are_contributed_when_enabled` passes; codex-memories-extension all-target locked check passes; full crate tests pass 8/8, including read/search success and legacy-schema rejection. Workspace all-target locked check passes and the target warning is absent; only independent existing TUI/CLI warnings remain. Target rustfmt check and `git diff --check` pass. Canonical main: the same focused test and crate all-target locked check pass using authoritative package name `codex-memories-extension`; an initial PM attempt used nonexistent shorthand `memories-extension` and failed package selection before compilation, not code validation. User artifacts remain untouched.
  commit: code `7f5ad77ee`; owner completion `ab885ec4c`; canonical merge `5e076f820`; completion record pending

- id: code-health-95-state-phase2-duplicate-parent-import
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `refactor/code-health-95-state-phase2-duplicate-parent-import`
  task_type: backend_test_scope_ownership_cleanup
  depends_on: canonical/staging `9b21c56e9` (code baseline `6740bca68`); independent of code-health-71
  files: `codex-rs/state/src/runtime/memories/tests/phase2_selection/locks_and_snapshots.rs` only, plus `.codex/pm-progress.md` owner completion evidence
  base_commit: `9b21c56e9`
  status: canonical_merged_complete
  design_intent: Give the phase2 lock/snapshot leaf test module one explicit parent-scope ownership import by deleting the exact duplicate, without changing memory selection, locking, snapshot, cooldown, or test behavior.
  current_problem_model: The file began with `use super::*;`, then `use pretty_assertions::assert_eq;`, then repeated `use super::*;`. Workspace all-target reported duplicate parent ownership. Both globs were the same lexical import; either one fully exposed the parent helpers/types used throughout the leaf.
  invariants: All phase2 global-lock, success-cooldown, snapshot, selection and persistence assertions execute unchanged; parent helper/type resolution remains unchanged; production memory behavior and APIs remain untouched.
  prohibited_paths: No warning suppression, underscore/dummy use, assertion or fixture rewrite, production change, broad import cleanup, mass formatting, or bundling the independent memories-extension/TUI/CLI warnings.
  expected_shape: Audit the leaf and parent scope plus introduction history, retain the single parent import that owns real helpers/types, and delete only the exact duplicate if confirmed.
  regression_matrix: Exact import/use/history inventory; focused locks/snapshots tests; state crate all-target and full tests; workspace all-target proving the target warning is absent; target rustfmt; `git diff --check`; fixed reviewer `/self/owner_dev/reviewer` Pass.
  history_and_ownership: Split commit `dbb995ef03` created this leaf with both identical `use super::*` declarations in the same scope. `b4b1b836b8` later inserted only `pretty_assertions::assert_eq` between them and did not give the first glob an independent owner. Parent `phase2_selection/mod.rs` has one parent glob; the retained leaf glob continues to import `StateRuntime`, claim enums, `ThreadId`/`Uuid`, and shared helpers.
  implementation: Deleted only the first exact duplicate `use super::*`; retained the identical leaf parent import adjacent to the test body. No assertion, fixture, test behavior, production code, API, or other import changed.
  independent_review: Fixed reviewer `/self/owner_dev/reviewer` returned Pass with no blocking findings, confirming exact same-scope duplication, no cfg/alias/macro boundary, complete retained ownership, and no unrelated churn.
  next_action: Complete. Canonical merge and canonical validation are finished; this test-scope-only cleanup requires no Runtime Capsule.
  validation: Owner checkout: focused `phase2_selection::locks_and_snapshots` tests pass 9/9; state all-target locked check passes; full state tests pass 138/138; workspace all-target locked check passes and the target duplicate-import warning is absent. Only independent existing memories-extension, TUI, CLI and other out-of-scope warnings remain. Target rustfmt check and `git diff --check` pass. Canonical main: focused tests pass 9/9 and state all-target locked check passes. User artifacts remain untouched.
  commit: code `e972db8d9`; owner completion `4d2d01e2c`; canonical merge `96c39eb43`; completion record pending

- id: code-health-94-agent-lifecycle-contract-drift
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `fix/code-health-94-agent-lifecycle-contract-drift`
  task_type: runtime_lifecycle_production_bugfix
  depends_on: canonical `513b85fae`; independent of code-health-71
  files: `codex-rs/agent-runtime/src/control_plan.rs`, `codex-rs/agent-runtime/src/status.rs`, and directly affected lifecycle contract tests/callers
  base_commit: `513b85fae`
  status: canonical_merged_installed_effective
  design_intent: Repair the production lifecycle precedence so runtime-owned event subscriptions remain observable even when live thread lookup temporarily fails, while preserving manager-unavailable and authoritative-final precedence and Interrupted recovery semantics.
  current_problem_model: Native `live_thread_activity_snapshot` can return `thread_found=false`, `status=None` and a nonzero subscription count because subscription ownership is independent of live thread lookup. The projection previously returned `NotLoaded` before observing that subscription. Separately, persisted `Interrupted` was prematurely sent through the final-status converter when live status was absent, bypassing subscription/turn liveness.
  before_after_precedence: Before, the live-status-absent branch used persisted status as an immediate final projection and returned missing-thread `NotLoaded` before subscription. After, manager unavailable remains highest; live/persisted Completed, Errored and Shutdown remain authoritative finals; otherwise subscription precedes missing/turn/status fallback. Interrupted remains non-final and projects Waiting with a subscription, Active with an active turn, and Final Interrupted only when idle. Missing with no live, persisted, subscription or turn facts remains NotLoaded.
  invariants: Retryable/interrupted work remains recoverable and observable; persisted and live authoritative finals remain above subscriptions; PendingInit plus persisted final remains final; no tool-name/provider/single-fixture special cases are introduced.
  prohibited_paths: No blanket change making Interrupted terminal, no ad hoc fixture branch, no stale missing+Running semantics, no weakening lifecycle coverage, and no bundling unrelated validation failures.
  implementation: Minimally reorders only `normalized_thread_lifecycle_from_inputs`: live-status-absent persisted status now enters the shared final/subscription/turn/fallback chain, while a subscription is checked before the missing-thread fallback when no status exists. Deletes the unreachable missing-thread+Running fixture and replaces the lifecycle test with an explicit precedence truth table.
  regression_matrix: The two exact failures; full agent-runtime tests; focused lifecycle/activity matrix; affected caller tests in thread/app-server surfaces if production changes; workspace all-target; target rustfmt; `git diff --check`; fixed reviewer Pass. Production runtime changes require app-server debug build and pending/complete Runtime Capsule delivery decision after canonical merge.
  independent_review: Fixed reviewer `/self/owner_dev/reviewer` first caught the test-only missing+subscription mismatch; after user-authorized production expansion, the same reviewer re-reviewed the production precedence and full truth table and returned Pass with no blocking findings.
  next_action: Complete. Canonical merge, full Runtime Capsule build, activation, restart and installed identity verification are finished.
  validation: Both original lifecycle tests pass individually. Agent-runtime passes 96/96 when excluding one independent role-config layer-count failure; the complete 97-test run fails only that unrelated assertion (`left=3`, `right=2`). Direct caller `post_turn_state_stops_waiting_after_child_completion_is_consumed` passes. `tree_resume_restores_completed_child_status_for_parent_wait_child` passes its direct normalized lifecycle and active assertions but fails later in list projection because completed message text is `None` instead of `Some(\"done\")`, reproducibly unrelated to this precedence. App-server debug build passes. Workspace all-target reaches app-server with 524 passed and 7 independent failures in persistence/display reconstruction, summary, tracing and session setup; the lifecycle-named failure is an existing stale-active-overlay assertion contradicted by its current helper contract and does not call this projection. Target rustfmt and `git diff --check` pass. User artifacts remain untouched.
  canonical_validation: Both exact lifecycle regressions pass on canonical main; agent-runtime all-target passes; app-server debug build passes. Canonical commit `5e8918a13` produced schema-v2 Runtime Capsule release `sha256:037fb6f075ca3f79cddf1db29576df57bbdc2867e649e8ecc41e5465546de2a1` with 293 entries. Runtime restart request `call_dcfa94e21a444ddb98be8b4ea7d58ec6` completed `committed_active`.
  delivery: Control revision `330832` shows matching externalCurrent/selected/active release, previous release `sha256:0b6a972f...a7411b24`, active launch phase `running`, payload PID `99468`/PGID `99468`, and app-server PID `99483` from the new artifact root. `pendingSelection` and `lastFailure` are null. Deep strict codesign verification passes; the runtime bundle is ad-hoc signed with identifier `com.openai.root-worker-prototype.runtime.dev`. Goal/thread state survived restart and remains active. Control supervision remains degraded because of pre-existing untracked Computer Use process-group cleanup evidence; it does not contradict the committed active candidate or matching running identities and was not mutated by this tranche.
  commit: owner staging `b49768563`; code `c85bc9e94`; owner completion `e59589599`; canonical merge `5e8918a13`; installed completion record pending

- id: code-health-93-agent-runtime-root-prefix-fixture-owner
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `refactor/code-health-93-agent-runtime-root-prefix-fixture-owner`
  task_type: backend_test_fixture_ownership_cleanup
  depends_on: canonical `1ebbd27ad`; independent of code-health-71
  files: `codex-rs/agent-runtime/src/control_plan.rs` and directly affected list-agents plan tests only
  base_commit: `1ebbd27ad`
  status: canonical_merged_complete
  design_intent: Remove or restore purpose to the unused root-path fixture in the global `/root` prefix isolation test while preserving the exact global namespace contract.
  current_problem_model: Canonical workspace all-target passes but warns that `let root = AgentPath::root()` is unused in `list_agents_plan_root_prefix_does_not_match_project_root_paths`; the test invokes planning from `/project` with absolute `/root`, so the variable may be stale setup or evidence of a lost assertion/case.
  invariants: Absolute `/root` prefix matching, project-root isolation, include_root semantics, candidate ordering and global path behavior remain unchanged.
  prohibited_paths: No underscore rename or dummy read, no weakening/removing assertions, no production path behavior change, no broad agent path refactor, and no bundling unrelated warnings.
  expected_shape: Audit the test's history and neighboring root-prefix cases. Delete the stale variable if its former role is already represented by explicit paths/assertions; otherwise restore the narrowly missing case/assertion that gives it semantic ownership.
  regression_matrix: Agent-runtime all-target check and full tests; focused list_agents_plan tests; exact root-prefix case inventory; workspace all-target warning disappearance; target rustfmt; `git diff --check`; fixed reviewer Pass.
  history_and_ownership: `c28bbaa2d06` introduced the local together with the root-prefix isolation test, but never used it in an input or assertion. The test's real inputs are current `/project`, absolute prefix `/root`, and candidates `/project` plus `/root/worker`; its assertions own virtual-root inclusion and project-root isolation. Neighboring cases own descendant prefix filtering/sorting, global absolute project prefixes, missing-path fallback and root-current no-prefix inclusion. Production computes the virtual root with its own `AgentPath::root()` and never models root as a live metadata candidate.
  implementation: Deleted only the stale test-local `let root = AgentPath::root();`; no assertion, fixture input, production path behavior, ordering or API changed.
  independent_review: Fixed reviewer `/self/owner_dev/reviewer` Pass with no blocking findings; reviewer confirmed the local was unused from introduction and existing cases fully retain the contract.
  validation: Agent-runtime all-target locked check Pass with the target warning absent; focused `list_agents_plan` filter Pass (5 tests, including the target); workspace all-target locked check Pass with only unrelated state/memories/TUI/CLI warnings; target rustfmt and `git diff --check` Pass; exact neighboring-case inventory retained. Full agent-runtime suite runs 97 tests: all five list-agents tests pass, but two unrelated existing lifecycle assertions fail (`agent_thread_activity_uses_runtime_facts_in_order`: missing thread expected inactive; `normalized_thread_lifecycle_projects_runtime_facts`: expected Interrupted but got EventSubscription waiting). Both failures reproduce individually and are independent of the one-line fixture deletion, so they were not modified or bundled.
  next_action: Complete. Canonical merge and canonical validation are finished; lifecycle-test drift is tracked separately as code-health-94. This test-only cleanup does not require a Runtime Capsule.
  canonical_validation: On canonical main, agent-runtime all-target passes, focused list_agents_plan tests pass 5/5, workspace all-target passes, and the stale-root warning is absent. The two independent lifecycle assertions remain isolated under code-health-94. `git diff --check` passes and user artifacts remain untouched.
  commits: staging `608115278`; code `f13630806`; owner completion `8b4db3f00`; canonical merge `0a7fc4334`; completion record pending

- id: code-health-92-config-precedence-test-module-owner
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `fix/code-health-92-config-precedence-test-module-owner`
  task_type: backend_test_coverage_ownership_recovery
  depends_on: canonical `a3ebb84f8`; independent of code-health-71
  files: `codex-rs/config/src/runtime/config_tests/fixtures_and_requirements/precedence_and_setup.rs`, `codex-rs/config/src/runtime/mod.rs`, and directly affected config tests only
  base_commit: `a3ebb84f8`
  status: canonical_merged_complete
  design_intent: Recover or correctly remove the precedence/setup test module's orphaned test functions so meaningful configuration contracts execute again, while eliminating duplicate scope imports and preserving production behavior.
  current_problem_model: Canonical workspace all-target passes but reports a duplicate/unused `use super::*`, a dead `test_config` helper, and eight dead functions in precedence_and_setup.rs whose names and bodies are test-shaped but several lack `#[test]`/`#[tokio::test]`. This may be split damage that silently disabled coverage.
  invariants: Config precedence, requirements, trust/sandbox, OAuth callback and provider validation semantics remain unchanged; restored tests must assert existing behavior, not rewrite production to fit stale expectations.
  prohibited_paths: No deleting test-shaped functions merely to silence warnings, no blanket `allow(dead_code)`, no mass attribute addition without history/body audit, no production behavior/API changes, no broad config test reorganization, and no bundling unrelated warnings.
  expected_shape: Audit pre-split history and every warned function. Restore exact test attributes/import ownership where coverage was accidentally orphaned; delete only truly duplicate imports or obsolete helpers with proof. If restored tests reveal real regressions, report and split them rather than weakening assertions.
  regression_matrix: Exact warned-function inventory and nonzero execution proof; config-service all-target check; focused restored tests; full config-service tests; workspace all-target warning disappearance; target rustfmt; `git diff --check`; fixed reviewer Pass.
  history_and_ownership: Before split commit `dbb995ef03`, the monolithic config_tests.rs at `84780e92c0f` shows exact `#[tokio::test]` ownership for all seven orphaned contract tests. The split dropped those attributes, retained only `#[cfg(unix)]` on the alias test, and duplicated `use super::*`. The shared runtime `test_config` once served core cross-module tests, but core split `405ae7c28f` migrated/deleted its consumers; current exact inventory finds no consumer, while newer exec-policy tests own a local `(TempDir, Config)` helper that keeps the TempDir alive.
  function_disposition: Restored historical `#[tokio::test]` on profile precedence, unset web-search requirements warning, Unix canonical-cwd alias isolation, legacy Ollama rejection, untrusted workspace-write sandbox, implicit-default read-only fallback, and MCP OAuth callback URL loading. Deleted only the obsolete zero-consumer runtime `test_config` helper. Removed one exact duplicate `use super::*`.
  implementation: Test attributes/import/helper ownership only; no production config logic, assertion, schema, provider behavior or public API changed.
  independent_review: Fixed reviewer `/self/owner_dev/reviewer` Pass with no blocking findings; all seven attributes and Unix cfg ordering matched pre-split history, and helper deletion had no missed consumer.
  validation: `cargo test --manifest-path codex-rs/Cargo.toml -p config-service --locked -- --list` lists all seven restored tests; each focused name filter executes exactly one test and passes; config-service all-target locked check Pass; full config-service suite Pass (501 tests); workspace all-target locked check Pass with all nine target warnings absent and only unrelated state/agent/memories warnings; target rustfmt Pass using `skip_children=true` for runtime/mod.rs to avoid unrelated child-module formatting drift; exact ownership/consumer inventory and `git diff --check` Pass.
  next_action: Complete. Canonical merge and canonical validation are finished; this debug-test coverage recovery does not require a Runtime Capsule.
  canonical_validation: On canonical main, full config-service tests pass 501/501, workspace all-target passes, and all nine target warnings are absent. Seven restored tests execute under the runner; production config code/API remain unchanged. `git diff --check` passes and user artifacts remain untouched.
  commits: staging `d9579b2d5`; code `4630444e4`; owner completion `492a6bd97`; canonical merge `8053d5d6a`; completion record pending

- id: code-health-91-mcp-tool-call-metadata-fixture-owner
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `refactor/code-health-91-mcp-tool-call-metadata-fixture-owner`
  task_type: backend_test_fixture_ownership_cleanup
  depends_on: canonical `f7112ae5d`; independent of code-health-71
  files: `codex-rs/mcp-service/src/tool_call_flow.rs` and directly affected MCP metadata-flow tests only
  base_commit: `f7112ae5d`
  status: canonical_merged_complete
  design_intent: Reconcile the fake host's unused metadata state with the production metadata lookup contract: remove genuinely stale fixture state, or wire and assert it only if the current top-level tests are intended to own metadata propagation coverage.
  current_problem_model: Canonical workspace all-target passes but warns that `FakeTopLevelHost.metadata` is never read. Production `handle_mcp_tool_call` obtains metadata through `McpToolMetadataLookupHost`, then uses it for app policy, approval, connector metrics and approved execution; the fake currently returns empty lookup inputs and ignores metadata parameters.
  invariants: Production metadata lookup/approval/metrics/execution behavior, MCP event ordering, public traits and existing test semantics remain unchanged unless a real missing contract test is added.
  prohibited_paths: No `allow(dead_code)`, no reading the field solely to silence the warning, no production behavior change, no mock-only branch in production, no speculative broad metadata framework, and no bundling other warnings.
  expected_shape: Audit history, the lookup helper, fake trait implementation and existing metadata coverage across mcp-service. If coverage already lives elsewhere, delete the stale fake field; if this fixture is the intended owner, implement the minimal faithful fake lookup and add focused assertions that exercise real production propagation.
  regression_matrix: MCP-service all-target check and full tests; focused top-level tool-call and metadata-flow tests; exact metadata coverage inventory; workspace all-target warning disappearance; target rustfmt; `git diff --check`; fixed reviewer Pass.
  history_and_ownership: `6b6d16abf0` introduced the field when the old FakeTopLevelHost implementation returned `self.metadata.clone()` from a direct `McpToolCallHost::lookup_mcp_tool_metadata` method. The later split to `McpToolMetadataLookupHost` changed this fake to return empty tools/connectors but left the field behind. No top-level test has ever configured or asserted it. Lookup/build ownership lives in tool_call_metadata tests; approval/request metadata ownership lives in tool_call_approval tests; connector tags, request metadata, file inputs and auth elicitation ownership live in tool_call_execution tests. The top-level suite owns disabled/decline skip lifecycle, event ordering and metrics only.
  implementation: Deleted only the stale `FakeTopLevelHost.metadata` field. Production lookup/approval/metrics/execution, event ordering, public traits and all test behavior are unchanged; no dummy read or replacement test was added.
  independent_review: Fixed reviewer `/self/owner_dev/reviewer` Pass with no blocking findings; reviewer agreed a new top-level propagation test would blur existing module ownership.
  validation: `cargo check --manifest-path codex-rs/Cargo.toml -p mcp-service --all-targets --locked` Pass; full `cargo test --manifest-path codex-rs/Cargo.toml -p mcp-service --locked` Pass (143 tests); focused `tool_call_flow::tests::` Pass (2 tests) and `tool_call_metadata::tests::` Pass (7 tests); workspace all-target locked check Pass with unrelated existing warnings only and the target warning absent; target rustfmt check Pass with only the repository's stable-rustfmt/nightly-option notice; exact ownership inventory and `git diff --check` Pass.
  next_action: Complete. Canonical merge and canonical validation are finished; this test-fixture-only cleanup does not require a Runtime Capsule.
  canonical_validation: On canonical main, mcp-service all-target passes, full mcp-service tests pass 143/143, workspace all-target passes, and the FakeTopLevelHost metadata warning is absent. Existing unrelated warnings remain. `git diff --check` passes and user artifacts remain untouched.
  commits: staging `e5a33ac54`; code `d1fcf1666`; owner completion `f1f33d6de`; canonical merge `114e2a250`; completion record pending

- id: code-health-90-app-server-notification-experimental-import-owner
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `refactor/code-health-90-app-server-notification-experimental-import-owner`
  task_type: protocol_import_ownership_cleanup
  depends_on: canonical `c12c78e0b`; independent of code-health-71
  files: `codex-rs/app-server-protocol/src/protocol/item/notifications.rs` and directly affected schema/protocol tests only
  base_commit: `c12c78e0b`
  status: canonical_merged_complete
  design_intent: Remove or correctly restore ownership of the stale `ExperimentalApi` macro import without changing notification wire/schema stability or experimental gating semantics.
  current_problem_model: Canonical workspace all-target passes but warns that `codex_experimental_api_macros::ExperimentalApi` is unused in item/notifications.rs, including the schema-export build path; unlike sibling request/protocol modules, no notification type in this file visibly derives the macro.
  invariants: Notification serde/TS/JSON schema shapes, stable-versus-experimental classification, public API and generated bindings remain unchanged unless history proves an omitted derive is the actual regression.
  prohibited_paths: No warning suppression, no blanket import, no adding `ExperimentalApi` derives merely to consume the import, no wire/schema change without contract evidence, no mass formatting, and no bundling other warnings.
  expected_shape: Audit all derives/attributes, schema-export feature builds, generated artifacts and history. Prefer deleting the stale feature-gated import if no type owns it; restore a missing derive only with direct historical/protocol evidence and focused compatibility tests.
  regression_matrix: App-server-protocol default and schema-export all-target checks; focused protocol/schema tests relevant to item notifications; generated artifact diff or proof of no schema change; workspace all-target warning disappearance; target rustfmt; `git diff --check`; fixed reviewer Pass.
  history_and_ownership: `dbb995ef03` created requests.rs and notifications.rs during the item protocol split and copied the feature-gated import into both. requests.rs has the real owner (`CommandExecutionRequestApprovalParams` derives `ExperimentalApi` and has two `#[experimental]` fields); notifications.rs has never contained a macro derive, attribute or invocation, so the import was stale rather than evidence of an omitted notification derive.
  implementation: Removed only the feature-gated `ExperimentalApi` import from notifications.rs. No notification type, serde/TS/JSON schema attribute, export aggregation, stable/experimental classification or public API changed.
  independent_review: Fixed reviewer `/self/owner_dev/reviewer` Pass; no blocking findings and no re-review required.
  validation: `cargo check --manifest-path codex-rs/Cargo.toml -p app-server-protocol --all-targets --locked` Pass; same command with `--features schema-export` Pass and the target warning is absent; `cargo check --manifest-path codex-rs/Cargo.toml --workspace --all-targets --locked` Pass with unrelated pre-existing warnings only; target `rustfmt --edition 2024 --check` Pass (stable rustfmt reports only the repository's nightly imports_granularity warning); exact inventory confirms zero ExperimentalApi use in notifications.rs and preserves the real requests.rs owner; `git diff --check` Pass.
  schema_and_tests: A temporary-root `write_schema_fixtures` run succeeded. All 15 notification/ServerNotification TypeScript artifacts match tracked fixtures byte-for-byte; 12/15 JSON artifacts match byte-for-byte. The only JSON differences are ItemStartedNotification, ItemCompletedNotification and ServerNotification transitively gaining the already-known BrowserAnnotationSelection/browserAnnotation fixture drift; no tracked schema file changed. The authoritative schema fixture test compiled but its 2 assertions fail on that unrelated existing drift. Protocol lib tests are 241/242; the only failure is the unrelated existing `serialize_client_response` thread fixture missing `model` and `reasoningEffort`.
  next_action: Complete. Canonical merge and canonical validation are finished; this code-health-only cleanup does not require an independent Runtime Capsule.
  canonical_validation: On canonical main, app-server-protocol default all-target and schema-export all-target checks pass; workspace all-target passes and no longer reports the notifications.rs ExperimentalApi warning. Existing warnings remain independent. `git diff --check` passes and user artifacts remain untouched.
  commits: staging `0b65228d0`; code `6329a01da`; owner completion `f00da13a5`; canonical merge `f16ddcc05`; completion record pending

- id: code-health-89-skill-service-test-layer-entry-owner
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `fix/code-health-89-skill-service-test-layer-entry-owner`
  task_type: backend_test_type_ownership_fix
  depends_on: canonical `f8ee0e700`; independent of code-health-71
  files: `codex-rs/skill-service/src/loader.rs` and only directly affected test ownership
  base_commit: `f8ee0e700`
  status: canonical_merged_complete
  design_intent: Restore the test-only layer conversion helper's explicit ownership of `SkillConfigLayerEntry` at the current API boundary without duplicating the type or broadening production imports.
  current_problem_model: After code-health-88, canonical workspace all-target fails in `skill-service/src/loader.rs:1786` because a cfg(test) helper constructs `SkillConfigLayerEntry` while loader.rs imports only `SkillConfigLayerStack` and `SkillConfigLayerStackOrdering` from skill-service-api.
  invariants: Skill layer ordering, disabled-layer inclusion, config-folder projection, production imports/API and test behavior remain unchanged.
  prohibited_paths: No duplicate type, no new compatibility re-export, no production behavior change, no helper rewrite merely to avoid the import, no warning suppression, and no bundling unrelated warnings/failures.
  expected_shape: Audit the type's authoritative declaration/re-export and split history, then add the narrowest explicit test ownership import at the correct scope; remove a stale reference instead only if history and coverage prove the helper obsolete.
  regression_matrix: Skill-service all-target check and full tests; focused layer-stack conversion coverage nonzero; workspace all-target progression; target rustfmt; exact ownership search; `git diff --check`; fixed reviewer Pass.
  next_action: Complete. Canonical merge and canonical validation are finished; this test-only ownership repair requires no Runtime Capsule.
  validation: `SkillConfigLayerEntry` is authoritatively declared in `skill-service-api/src/config_layers.rs` and publicly exported by that API crate. History shows `0a9d202907` introduced the config-layer conversion helper together with an explicit Entry import from the then-current API owner; split commit `84780e92c0` retained the helper and migrated Stack/Ordering imports to skill-service-api but omitted Entry. The type has one loader use, inside a cfg(test) helper, so the fix adds an explicit `#[cfg(test)] use skill_service_api::SkillConfigLayerEntry` next to the sibling owner imports. The helper's LowestPrecedenceFirst ordering, `include_disabled = true`, config/config-folder/disabled projection, production imports/API and behavior remain unchanged. Fixed reviewer returned Pass with no blocking finding. On canonical main, `cargo check --manifest-path codex-rs/Cargo.toml -p skill-service --all-targets --locked` passes; full skill-service tests pass with 52 tests; focused `skill_roots_from_layer_stack` coverage passes 3/3. Canonical workspace all-target passes completely; existing app-server-protocol/config/state/mcp/tui and other warnings remain independent and were not bundled. Direct target rustfmt, exact declaration/export/import/use inventory and `git diff --check` pass. Existing user artifacts remain untouched.
  commit: owner staging `7b0c35b05`; owner code `b7096c6de`; owner progress `e216c3bd2`; canonical merge `8a3158be5`; completion record pending.

- id: code-health-88-permissions-service-api-test-dependency-owner
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `fix/code-health-88-permissions-service-api-test-dependency-owner`
  task_type: backend_test_dependency_ownership_fix
  depends_on: canonical `b43acb16c`; independent of code-health-71 and skill-service
  files: `codex-rs/permissions-service-api/Cargo.toml`, `codex-rs/permissions-service-api/src/amend.rs`, and the exact lockfile edges only if required
  base_commit: `b43acb16c`
  status: canonical_merged_complete
  design_intent: Restore the permissions-service-api amend tests' direct test dependency ownership while keeping both dependencies out of the production graph and preserving the existing filesystem contract tests.
  current_problem_model: After code-health-87, canonical workspace all-target reaches `permissions-service-api/src/amend.rs` and fails because its test module imports `pretty_assertions::assert_eq` and `tempfile::tempdir` without manifest declarations.
  invariants: Production dependencies, public API, permission amendment behavior, filesystem assertions and unrelated crates remain unchanged.
  prohibited_paths: No production dependency, no replacement ad-hoc temporary directory, no downgrade to standard assertions without ownership/history evidence, no test deletion/ignore, no warning suppression, and no bundling skill-service or unrelated warnings.
  expected_shape: Audit split history and current direct uses, then declare only the directly required test dependencies under `[dev-dependencies]`; update only exact lockfile package edges required by Cargo.
  regression_matrix: Permissions-service-api all-target check and full tests; normal/dev dependency graph inspection; workspace all-target progression; target formatting only if source changes; `git diff --check`; fixed reviewer Pass.
  next_action: Complete. Canonical merge and canonical validation are finished; this test-only dependency repair requires no Runtime Capsule.
  validation: History proves an exact migration omission. `428b278d3f` created `codex-execpolicy-api` with `pretty_assertions` and `tempfile` in both its dev manifest and lock package entry. `84780e92c0` then renamed `amend.rs` 100% into permissions-service-api, preserving its six filesystem contract tests, but dropped both dev edges from the new manifest and lock entry. Current inventory confirms the test module directly imports both crates; its six real temp directories cover file creation, append/newline, network rule and combined-rule behavior, while pretty assertions retain exact file/error diagnostics. The fix restores only the two workspace dev-dependencies plus the matching permissions-service-api lock package edges; `amend.rs`, production dependencies/API, assertions and test count are unchanged. Fixed reviewer returned Pass with no blocking finding. On canonical main, `cargo check --manifest-path codex-rs/Cargo.toml -p permissions-service-api --all-targets --locked` passes and full package tests pass 6/6. Cargo tree proves both crates are absent from the normal graph and direct in the dev graph. Canonical workspace all-target advances beyond permissions-service-api and next fails independently in skill-service tests because `SkillConfigLayerEntry` is missing; not bundled. No source changed, so rustfmt was not run. `git diff --check` passes and existing user artifacts remain untouched.
  commit: owner staging `46c8902e7`; owner code `c33f1fd5e`; owner progress `a964fde09`; canonical merge `a0a677659`; completion record pending.

- id: code-health-87-config-types-test-tempfile-owner
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `fix/code-health-87-config-types-test-tempfile-owner`
  task_type: backend_test_dependency_ownership_fix
  depends_on: canonical `9f7da01d3`; independent of code-health-71
  files: `codex-rs/config-types/Cargo.toml`, `codex-rs/config-types/src/memories.rs`, and the exact lockfile edge only if required
  base_commit: `9f7da01d3`
  status: canonical_merged_complete
  design_intent: Restore the narrow test-only dependency ownership needed by config-types memory tests without expanding the production dependency graph or changing test semantics.
  current_problem_model: Canonical workspace all-target check fails at `config-types/src/memories.rs:261` because the lib-test target calls `tempfile::tempdir()` while `codex-config-types` does not declare `tempfile`; current `[dev-dependencies]` contains only `pretty_assertions`.
  invariants: Production dependencies, public API, memory config behavior, test assertions and unrelated crates remain unchanged.
  prohibited_paths: No production dependency, no replacement ad-hoc temporary-directory implementation, no test deletion/ignore, no warning suppression, no bundling permissions-service-api, skill-service or unrelated warnings.
  expected_shape: Audit declaration ownership and split history, then add or restore only the directly required test dependency under `[dev-dependencies]`; update the lockfile only if Cargo requires an exact package edge.
  regression_matrix: Config-types all-target check and full tests; exact dependency graph inspection; workspace all-target progression to the next independent failure; target formatting if source changes; `git diff --check`; fixed reviewer Pass.
  next_action: Complete. Canonical merge and canonical validation are finished; this test-only dependency repair requires no Runtime Capsule.
  validation: History shows `config-types` was split out by `428b278d3f`; later commit `3a1f1da713` added the compact replacement-file contract test with its direct `tempfile::tempdir()` call but did not add a config-types manifest or lockfile edge. Current inventory confirms this is config-types' only direct tempfile use and that the real temporary directory is required to construct a platform-correct absolute path; no narrower existing helper owns it. The fix adds exactly `tempfile = { workspace = true }` under config-types `[dev-dependencies]` plus the matching `codex-config-types` lockfile package edge; `memories.rs`, production dependencies/API and assertions are unchanged. Fixed reviewer returned Pass with no blocking finding. On canonical main, `cargo check --manifest-path codex-rs/Cargo.toml -p codex-config-types --all-targets --locked` passes and full config-types tests pass 26/26. Cargo tree proves tempfile is absent from the normal graph and present only in the direct dev graph. Canonical workspace all-target advances beyond config-types and next fails independently in permissions-service-api tests on missing `pretty_assertions`/`tempfile`; skill-service and warnings were not bundled. No source changed, so rustfmt was not run. `git diff --check` passes and existing user artifacts remain untouched.
  commit: owner staging `bcafb8a3f`; owner code `a9fda6ccf`; owner progress `2a5246ed3`; canonical merge `8ac97d63f`; completion record pending.

- id: code-health-86-model-provider-info-test-module-owner
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `fix/code-health-86-model-provider-info-test-module-owner`
  task_type: backend_test_module_compile_contract_fix
  depends_on: canonical `9fd5a7a2a`; independent of code-health-71
  files: `codex-rs/model-service-api/src/provider_info.rs`, missing/moved provider-info tests and only directly affected test ownership
  base_commit: `9fd5a7a2a`
  status: canonical_merged_complete
  design_intent: Reconcile the model provider-info test module declaration with its current owner while preserving meaningful provider contract coverage; do not delete the declaration merely to compile.
  current_problem_model: `provider_info.rs:661` declares a tests module resolved as missing `model_provider_info_tests.rs`. Owner must determine whether the tests moved, were accidentally deleted during a split, or the path/name is stale.
  invariants: Provider configuration/default/header/auth semantics, public API, production module layout and real test coverage remain unchanged.
  prohibited_paths: No empty placeholder, no orphan-declaration deletion without coverage proof, no production behavior/API change, no broad test move, no warning suppression, and no bundling skill-service/config-types failures.
  expected_shape: Audit repository/history/current equivalent tests; point to the true existing owner or restore only otherwise-lost provider-info contracts under a correctly named module, keeping coverage at the narrowest current owner.
  regression_matrix: Model-service-api all-target and full tests; provider-info focused tests nonzero; exact stale-path/coverage ownership search; workspace all-target progression; target rustfmt; `git diff --check`; fixed reviewer Pass.
  next_action: Complete. Canonical merge and canonical validation are finished; this test-only repair requires no Runtime Capsule.
  validation: History identifies split commit `84780e92c0` as the regression: it renamed `model-provider-info/src/lib.rs` to `model-service-api/src/provider_info.rs` at 99% similarity, deleted the 22-test sibling `model_provider_info_tests.rs`, and left its `#[path] mod tests` declaration intact. The current owner now has a real 20-test sibling module covering provider TOML/wire parsing, timeout/retry defaults and caps, remote compaction, command auth defaults/zero refresh/conflicts, OpenAI and Bedrock defaults/headers/auth, actor authorization, AWS conflicts, configured-provider merge/validation and inline model-option projection. The four restored test-only dependencies are dev-only and the lockfile entry is synchronized; production code/API/layout are unchanged. Fixed reviewer returned Pass with no blocking finding. On canonical main, `cargo check --manifest-path codex-rs/Cargo.toml -p model-service-api --all-targets --locked` passes; focused provider-info tests pass 20/20; full model-service-api tests pass 54/54. Workspace all-target progresses beyond model-service-api and next fails independently because permissions-service-api tests lack `pretty_assertions` and `tempfile`; not bundled. Exact declaration/file ownership inventory, direct rustfmt check for the new file and `git diff --check` pass. Package-wide fmt check remains blocked by pre-existing formatting drift in untouched model-service-api files; no mass-format churn was applied. Existing user artifacts remain untouched.
  commit: owner `4dc5c0972`; canonical merge/progress `ae7fcb150`; completion record pending.

- id: code-health-85-tool-types-discovery-test-owner
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `fix/code-health-85-tool-types-discovery-test-owner`
  task_type: backend_unit_test_dependency_contract_fix
  depends_on: canonical `38b336f68`; independent of code-health-71
  files: `codex-rs/tool-types/src/tool_discovery_tests.rs` only
  base_commit: `1f56211cb`
  status: canonical_merged_complete
  design_intent: Restore tool-types discovery test compilation by aligning four tool schema/type references with their current owner through the narrowest test-only boundary, without creating a production dependency cycle or duplicate DTOs.
  current_problem_model: Split commit `84780e92c0` changed tool-types' own discovery tests to reference the upper-layer `tool_service_api`, even though all four contracts are declared by tool-types and the service API only depends on and re-exports them. The stale references no longer resolve and adding the reverse dependency would create a package cycle.
  invariants: Tool discovery schema/output behavior, production dependency direction, public types and test expectations remain unchanged.
  prohibited_paths: No production dependency without graph evidence, no local type duplication, no changing test fixtures/assertions, no circular dependency, no warning suppression, and no bundling skill-service/config-types failures.
  expected_shape: Audit declarations/re-exports/dependency graph/history; prefer current-owner imports already available to tests, otherwise add only an evidence-backed dev-dependency if acyclic and truly test-owned.
  regression_matrix: Tool-types all-target and full tests; focused tool-discovery tests nonzero; cargo tree proves dependency scope and no cycle; workspace all-target progression; target rustfmt; `git diff --check`; fixed reviewer Pass.
  next_action: Complete. Continue with the independent model-service-api/skill-service/config-types failures.
  validation: Owner read the complete discovery test, crate exports/manifests and type declarations, and audited dependency history/graph. `JsonSchema`, `ResponsesApiTool`, `ToolSpec` and `LoadableToolSpec` are declared and exported by tool-types; codex-tool-service-api has the one-way production dependency on tool-types and merely re-exports them. Adding a reverse dev edge would create `tool-types -> codex-tool-service-api -> tool-types`, so the fix adds no dependency. It removes all four stale `tool_service_api` references: `JsonSchema` and `ResponsesApiTool` now import explicitly from the owner crate root, while `ToolSpec` and `LoadableToolSpec` remain available through the parent `tool_discovery` module and `use super::*`. Fixed reviewer first caught the child-module scope distinction, then returned Pass after the two explicit owner imports were added. Owner and canonical `cargo check -p tool-types --all-targets --locked` pass; focused discovery tests run 3/3 and full tool-types tests run 18/18. Cargo tree shows tool-types has no service API normal or dev edge, while codex-tool-service-api retains its one-way normal edge to tool-types. Workspace all-target advances beyond tool-types and next fails independently because model-service-api references a missing test file, skill-service lacks `SkillConfigLayerEntry`, and config-types tests lack `tempfile`; none were bundled. Target rustfmt and `git diff --check` pass. Existing user artifacts remain untouched.
  commit: owner `c0268a285`; owner progress and canonical merge `eea98971b`; no Runtime Capsule required.

- id: code-health-84-analytics-thread-test-fixture-ownership
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `fix/code-health-84-analytics-thread-test-fixture-ownership`
  task_type: backend_test_fixture_schema_contract_fix
  depends_on: canonical `eca6629e8`; completes runtime validation for code-health-83; independent of code-health-71
  files: `codex-rs/analytics/src/client_tests.rs` and `codex-rs/analytics/src/analytics_client_tests.rs` two `Thread` fixtures only
  base_commit: `b700b19fa`
  status: canonical_merged_complete
  design_intent: Update two analytics `Thread` fixtures to the current authoritative DTO schema with scenario-correct explicit values, preserving their analytics meaning and future schema-drift visibility.
  current_problem_model: Analytics tests now compile past all assertion-macro errors but two explicit `app_server_protocol::Thread` fixtures omit required fields `model`, `reasoning_effort` and `stats`.
  invariants: Analytics scenario semantics, emitted payloads, DTO schema/defaults, production code and assertions remain unchanged.
  prohibited_paths: No wildcard/default update without fixture-specific evidence, no DTO/schema change, no changing expected payloads, no production helper modification, no warning suppression, and no bundling skill-service/computer-use failures.
  expected_shape: Audit field meanings/defaults, current builders and field-introduction history; add explicit neutral or scenario-derived values to exactly the two fixtures.
  regression_matrix: Analytics all-target and full tests; focused analytics-client tests proving code-health-83; exact two-fixture inventory; workspace all-target progression; target rustfmt; `git diff --check`; fixed reviewer Pass.
  next_action: Complete. Continue with the independent tool-types/skill-service/config-types failures.
  validation: Owner confirmed analytics contains exactly two direct `app_server_protocol::Thread` literals. `model` and `reasoning_effort` mean the latest persisted future-turn overrides; history `986ff1cc7c` previously added explicit `None` to these exact fixtures, while current DTO commit `fd90677baf` restored the fields without resynchronizing them. The outer response model `"gpt-5"` remains a separate current-response value and is not copied into thread metadata. `stats`, introduced by `26df823d99`, is bounded history-derived data; these synthetic fixtures have no persisted history or compaction facts, so explicit `None` is correct and omitted from serialized payloads. Owner added exactly `model: None`, `reasoning_effort: None` and `stats: None` to each fixture, with no wildcard default, assertion, payload, DTO/schema or production change. Fixed reviewer returned Pass and confirmed inventory, ordering, types and semantics. Owner and canonical `cargo check -p codex-analytics --all-targets --locked` pass; focused `analytics_client_tests` run 62/62 and full analytics tests run 70/70, completing code-health-83 runtime validation. Workspace all-target advances beyond analytics and next fails independently in tool-types (`tool_service_api` unresolved), skill-service (`SkillConfigLayerEntry` unresolved) and config-types tests (`tempfile` unresolved); none were bundled. Direct target rustfmt check remains blocked only by pre-existing import-order/blank-line drift in the two files, so prohibited mass-format churn was not applied. Exact two-fixture inventory and `git diff --check` pass. Existing user artifacts remain untouched.
  commit: owner `28c23ff51`; owner progress and canonical merge `da176e6b3`; no Runtime Capsule required.

- id: code-health-83-analytics-test-assertion-owner
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `fix/code-health-83-analytics-test-assertion-owner`
  task_type: backend_test_scope_compile_contract_fix
  depends_on: canonical `34269711c`; independent of code-health-71
  files: `codex-rs/analytics/src/analytics_client_tests.rs` and its four assertion-owning leaf modules only
  base_commit: `15384a514`
  status: canonical_merged_complete
  design_intent: Restore analytics test compilation by assigning the intended assertion macro to the actual assertion-owning leaf modules, removing accidental glob-import ownership without changing analytics behavior or expectations.
  current_problem_model: Split commit `dbb995ef03` moved assertions into four leaf modules but left `pretty_assertions::assert_eq` at parent module scope. Each leaf's `use super::*` then imported that macro alongside the standard prelude macro, creating E0659 across every leaf assertion.
  invariants: Analytics payloads, event lifecycle semantics, production API/visibility, test bodies and expectations remain unchanged.
  prohibited_paths: No per-assertion qualification churn without module-level evidence, no replacing/removing assertions, no warning suppression, no production import/re-export change, no mass formatting, and no bundling skill-service/protocol/computer-use failures.
  expected_shape: Remove an unused/leaking shared assertion import if the parent owns no assertions and explicitly import the intended macro at each actual assertion-owning leaf; otherwise choose the narrowest equivalent module boundary proven by inventory.
  regression_matrix: Analytics all-target check and full tests; exact affected leaf/assertion counts; focused analytics-client tests nonzero; workspace all-target progression; target rustfmt; `git diff --check`; fixed reviewer Pass.
  next_action: Complete. Code-health-84 removed the two independent fixture blockers and canonical focused/full analytics tests pass. No Runtime Capsule delivery is required.
  validation: Owner fully inventoried the parent and four split leaves. Before the fix, the parent owned one `assert_eq!` use plus a module-scope pretty macro import that leaked through each leaf's glob import; the leaves contained exactly 140 assertions in `lifecycle_and_reviews`, 21 in `path_and_lines`, 98 in `subagents_skills_plugins` and 22 in `turn_metrics` (281 total). The fix removes the parent module-scope import, places it inside the sole parent helper that asserts, and adds one explicit pretty macro import to each of the four leaves. No assertion body, expectation or production code changed. Fixed reviewer returned Pass and confirmed all five ownership scopes and counts. Analytics all-target and both focused/full test commands now contain no E0659 and advance to two independent E0063 fixture-schema errors: `analytics/src/client_tests.rs:122` and `analytics/src/analytics_client_tests.rs:164` omit new `Thread` fields `model`, `reasoning_effort` and `stats`; per scope these were not bundled, so no tests execute yet. Workspace all-target reports those same analytics fixture errors plus an independent skill-service `SkillConfigLayerEntry` lookup error. Four modified leaf files pass direct rustfmt check. Package fmt check remains independently blocked by pre-existing import ordering and blank-line drift in the parent and untouched `client_tests.rs`; mass formatting was not bundled. Exact assertion/import inventory and `git diff --check` pass. Existing user artifacts remain untouched.
  commit: owner `7c6cde0e5`; owner progress and canonical merge `eca6629e8`; no Runtime Capsule required.

- id: code-health-82-rmcp-client-remote-exec-test-dependency-owner
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `fix/code-health-82-rmcp-client-remote-exec-test-dependency-owner`
  task_type: backend_integration_test_dependency_contract_fix
  depends_on: canonical `ad2ed0e00`; independent of code-health-71
  files: `codex-rs/rmcp-client/Cargo.toml` and its `codex-rs/Cargo.lock` dependency edge only
  base_commit: `8b4de8c9f`
  status: canonical_merged_complete
  design_intent: Restore rmcp-client remote streamable-HTTP integration test compilation by aligning its three exec-server types with their current crate/dependency owner, without adding an unnecessary production dependency or weakening remote test coverage.
  current_problem_model: Three integration test targets share `streamable_http_test_support.rs`, which still correctly imports `Environment`, `ExecServerClient` and `RemoteExecServerConnectArgs` from their authoritative `codex_exec_server` owner, but the split-core dependency rewrite removed that crate without preserving the integration tests' test-only edge.
  invariants: Remote MCP test topology, exec-server launch/connect behavior, production rmcp-client dependencies/API and test scenarios remain unchanged.
  prohibited_paths: No production dependency for test-only use, no local duplicate/fake types, no disabling/gating tests to compile, no broad dependency changes, no warning suppression, and no bundling analytics/skill-service/protocol failures.
  expected_shape: Audit current type declarations, Cargo workspace dependencies and history; either restore the exact test-only dev-dependency or update imports/dependency to the current owner, choosing the smallest evidence-backed contract.
  regression_matrix: rmcp-client all-target check and full tests; exact three integration targets compile/run as environment permits; dependency graph/search proves test-only ownership; workspace all-target progression; target rustfmt; `git diff --check`; fixed reviewer Pass.
  next_action: Complete. Continue with the independent analytics test-scope failure.
  validation: Owner read the complete shared support and remote/recovery targets, audited all three type declarations/exports, workspace dependencies and history. `Environment`, `ExecServerClient` and `RemoteExecServerConnectArgs` remain declared and publicly exported by the concrete `codex-exec-server` crate; API/protocol crates do not own them. Commit `0e78ce80ee` introduced the remote tests while `codex-exec-server` was a production dependency; split-core commit `428b278d3f` replaced that production edge with API/protocol crates but omitted the still-required integration-test edge. The fix adds `codex-exec-server` only under rmcp-client dev-dependencies plus the matching single lockfile edge. Fixed reviewer first found the missing lock edge, then returned Pass after the two-line manifest/lock repair. Owner and canonical all-target checks pass under `--locked`; all three exact targets compile under `--locked --no-run`; recovery passes 4/4. The remote target starts its local MCP HTTP server but is typed blocked at runtime because `codex-utils-cargo-bin` cannot locate the external `codex` binary (`CARGO_BIN_EXE_codex` unset and no target/debug/codex); compilation itself passes. Full crate library tests pass 49/49, then the independent existing `computer_use_helper` target fails two assertions because actual tool count is 8 versus expected 6; not bundled. `cargo tree` proves `codex-exec-server` appears as a direct dev edge and is absent from normal edges. Workspace all-target advances past rmcp-client and next fails independently on analytics ambiguous `assert_eq!` test imports; not bundled. Package rustfmt check and `git diff --check` pass. Existing user artifacts remain untouched.
  commit: owner `d97b61f64`; owner progress and canonical merge `d7035af5d`; no Runtime Capsule required.

- id: code-health-81-state-memory-stage1-run-config-projection
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `fix/code-health-81-state-memory-stage1-run-config-projection`
  task_type: backend_test_database_contract_fix
  depends_on: canonical `c65e0bddc`; follows code-health-80 and is independent of code-health-71
  files: state memory stage1 claim SQL/row projection owner and only directly affected tests
  base_commit: `c65e0bddc`
  status: installed_effective
  design_intent: Restore the stage1 claim query/row decoding contract so every selected `ThreadRow` field, including `run_config`, is projected by the authoritative SQL path rather than patched in tests.
  current_problem_model: The production stage1 startup claim query maintained a stale hand-written `ThreadRow` projection. It omitted `run_config`, `title_initialized`, `subscriptions` and `thread_status`; decoding stopped at the first missing field, so five claim tests failed with `no column found for name: run_config`.
  invariants: Candidate filtering, ordering, claim caps, memory-mode behavior, watermarks, persistence schema and production result semantics remain unchanged.
  prohibited_paths: No test-only fake column, no decoder fallback/default that hides missing production projection, no schema migration without evidence, no changing test expectations, no broad query rewrite, no warning suppression, and no bundling the duplicate import warning or rmcp-client failure.
  expected_shape: Audit the five call paths, shared SQL builder/projection, `ThreadRow` decoder and field-introduction history; update the single authoritative production projection if all failures share it, and add/strengthen a focused contract assertion only if needed to prevent future DTO/projection drift.
  regression_matrix: Five failing stage1 tests plus full 14-test stage1 subset; state all-target and full 138-test suite; relevant query/row contract test; workspace all-target progression; target rustfmt; `git diff --check`; fixed reviewer Pass.
  next_action: Complete. Continue with the next independent workspace all-target failure.
  validation: Owner traced the real production chain from `memory-service/src/write/phase1.rs` through `MemoryStateRuntime` and `StateRuntime::claim_stage1_jobs_for_startup` to the SQL row and strict `ThreadRow::try_from_row` decoder. History identified `5e11bef8cb` as adding `run_config` to the DTO and canonical thread projections while missing this independent memory query. The fix removes the stale 27-line column copy and reuses authoritative `push_thread_select_columns`; FROM, joins, filters, ordering, caps and claim loop are unchanged. Fixed reviewer returned Pass with no blocking finding and confirmed SQL composition plus complete decoder-field coverage. Owner and canonical exact regressions passed 5/5; stage1 passed 14/14; state passed 138/138; state all-target, memory-service check and app-server debug build passed. Workspace all-target progressed to independent existing failures led by unresolved `codex_exec_server` imports in `codex-rmcp-client` tests, with additional unrelated analytics/skill-service test-target errors; none were bundled. Target rustfmt and `git diff --check` passed. Complete Capsule build produced schema v2 release `sha256:0b6a972f4e2281ce97ce7bb3fcb03028c2893bbd8107888b75086b86a7411b24` with 293 verified entries and source commit `5c86c0bb3a954fa4f6eeba644ea95a66be0a8667`. Restart `call_ac0e939d4e0c41c1bd7ee455a1ec87d4` returned `committed_active`; control revision 326276 shows matching external-current and active releases, running payload PID 58415, app-server PID 58421, null pending selection and null last failure. The active goal survived the restart unchanged. Existing user artifacts remained untouched.
  commit: owner `85e5b89e6`; owner progress and canonical merge `5c86c0bb3`; installed effective in `0b6a972f...a7411b24`.

- id: code-health-80-state-dto-test-fixture-ownership
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `fix/code-health-80-state-dto-test-fixture-ownership`
  task_type: backend_test_fixture_schema_contract_fix
  depends_on: canonical code base `eeadf1f17`; staged from `20b9bf593`; completes the compile blocker for code-health-79; independent of code-health-71
  files: `codex-rs/state/src/extract.rs`, `codex-rs/state/src/model/thread_metadata.rs`, `codex-rs/state/src/runtime/threads.rs` test fixtures only
  base_commit: `20b9bf593`
  status: canonical_merged_complete
  design_intent: Bring five state test fixtures up to the current authoritative DTO schema with semantically correct neutral values, without weakening explicit fixture intent or changing production behavior.
  current_problem_model: State all-target compilation had exactly five E0063 errors: four ordinary CLI `SessionMeta` fixtures omitted optional external-provider reconnect identity, and one expected `ThreadMetadata` fixture omitted optional root product mode. The fields were added after those explicit fixtures were written.
  invariants: Fixture scenarios, persisted/extracted values under test, production DTO defaults, serialization and runtime behavior remain unchanged.
  prohibited_paths: No wildcard/default update that hides future required fields without justification, no DTO/schema change, no changing asserted scenario semantics, no warning suppression, no bundling rmcp/protocol warnings or failures.
  expected_shape: Add explicit `external_reconnect: None` to the four ordinary CLI session fixtures and explicit `root_thread_mode: None` to the expected metadata fixture, matching authoritative defaults and the existing scenario without wildcard defaults.
  regression_matrix: State all-target check and full state tests; nonzero focused log-db and memory tests completing code-health-79 validation; exact five-fixture inventory; workspace all-target progression with next independent failure recorded; target rustfmt; `git diff --check`; fixed reviewer Pass.
  next_action: Complete. The independent memory stage1 `run_config` SQL projection drift is code-health-81. This test-only fixture update requires no Runtime Capsule delivery.
  validation: Field and history audit confirmed `SessionMeta.external_reconnect` was introduced by `11e7a86457` as an optional provider-owned reconnect descriptor with serde/default neutral `None`; all four affected fixtures represent ordinary CLI rollouts. `ThreadMetadata.root_thread_mode` was introduced by `7a8bd05700`; its builder/default row value and the source row for this expected fixture are `None`. Owner added exactly those five explicit neutral fields across three test-containing files, with no wildcard default, assertion, DTO/schema or runtime change. Fixed reviewer returned Pass and confirmed the inventory and semantics. Owner and canonical `cargo check --manifest-path codex-rs/Cargo.toml -p state --all-targets` passed, proving all five E0063 errors are closed. Canonical focused log-db tests passed 6/6. Owner and canonical full state tests compiled and ran 138 tests: 133 passed and five independent memory stage1 cases failed because a SQL projection lacks the newer `run_config` column. Focused memory tests ran 38 with 33 passing and the same five independent failures. Workspace all-target advanced beyond state and failed independently in `codex-rmcp-client` tests on unresolved `codex_exec_server` imports, while retaining unrelated warnings; none were bundled. Target rustfmt passed for all three files; exact five-fixture inventory and `git diff --check` passed. Existing user artifacts remained untouched.
  commit: owner `b035e8fd8`; owner progress `c65e0bddc`; canonical merge `c65e0bddc`.

- id: code-health-79-state-test-scope-ownership
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `fix/code-health-79-state-test-scope-ownership`
  task_type: backend_test_scope_compile_contract_fix
  depends_on: canonical code base `504377457`; staged from `cca62e34f`; independent of pending code-health-71 Windows-only branch
  files: six test-only files: `state/src/log_db.rs`, shared `runtime/memories/tests.rs`, and four memory test leaves with assertions
  base_commit: `cca62e34f`
  status: canonical_merged_complete
  design_intent: Restore state all-target compilation by making tests import their current runtime/type and assertion-macro owners explicitly, eliminating accidental glob-import ownership without changing state behavior or test expectations.
  current_problem_model: The split module tree left log-db tests relying on `StateRuntime` from an implicit parent scope. Memory `tests.rs` imported `pretty_assertions::assert_eq` despite containing no assertions, and four leaf modules inherited that macro through one or two `use super::*` layers, making all 97 leaf assertions ambiguous with the standard prelude macro.
  invariants: State runtime/database behavior, memory selection semantics, production API/visibility, test bodies and expectations remain unchanged.
  prohibited_paths: No production re-export solely for tests, no broad visibility change, no replacing/removing assertions, no blanket warning allow, no mass formatting, and no bundling protocol/MCP warnings or unrelated test failures.
  expected_shape: Import `crate::StateRuntime` inside log-db tests; remove the unused/leaking macro import from shared memory `tests.rs`; import `pretty_assertions::assert_eq` directly in each of the four assertion-owning leaf modules without changing assertion bodies.
  regression_matrix: State all-target check and full state tests; exact error/reference inventory; focused log-db and memory test subsets nonzero; workspace all-target progression with next independent failure recorded; targeted rustfmt; `git diff --check`; fixed reviewer Pass.
  next_action: Complete. Code-health-80 removed the dependent DTO compile blocker; remaining memory stage1 `run_config` failures are a separate tranche. This test-only scope fix requires no Runtime Capsule delivery.
  validation: Initial `cargo check --manifest-path codex-rs/Cargo.toml -p state --all-targets --message-format short` produced 107 errors: five missing `StateRuntime` references, 97 ambiguous `assert_eq` uses across four leaves (31/21/15/30), and five independent DTO fixture E0063 errors. History traced the memory layout and leaking shared macro import to split-core commit `dbb995ef036`; log-db tests lost their implicit runtime owner during the broader split. Owner changed only six test files (five additions, one deletion): one explicit `crate::StateRuntime`, removal of the unused shared macro import, and four explicit leaf `pretty_assertions::assert_eq` imports. Fixed reviewer returned Pass and confirmed all 97 assertions are covered with no missed leaf or production scope change. Code-health-80 then removed the five DTO compile blockers: state all-target passed, focused log-db tests passed 6/6, and focused memory tests compiled and ran all 38 tests, proving the explicit macro imports work; 33 passed while five independent stage1 tests failed only because their SQL projection omits `run_config`. Full state tests likewise ran 138 tests with 133 passing and the same five independent failures. Target rustfmt and `git diff --check` passed. Existing user artifacts remained untouched.
  commit: owner `b4b1b836b`; owner progress `eeadf1f17`; canonical merge `eeadf1f17`.

- id: code-health-78-sandboxing-api-shell-escalation-test-module-owner
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `fix/code-health-78-sandboxing-api-shell-escalation-test-module-owner`
  task_type: backend_test_module_compile_contract_fix
  depends_on: canonical code base `6cf7d3159`; staged from `a4e069038`; independent of pending code-health-71 Windows-only branch
  files: `codex-rs/sandboxing-api/src/shell_escalation.rs` test declaration and restored `codex-rs/sandboxing-api/src/shell_escalation_tests.rs`
  base_commit: `a4e069038`
  status: canonical_merged_complete
  design_intent: Restore sandboxing-api all-target compilation by reconciling the shell escalation test module declaration with the current test owner, preserving real contract coverage rather than blindly deleting or recreating a stale path.
  current_problem_model: Split-core commit `e5159b3e5a` moved the production policy engine into `sandboxing-api::shell_escalation`, deleted the former Unix `policy_engine_tests.rs`, but retained its module declaration. The deleted file mixed current owners: policy parsing/evaluation moved to permissions-service and is covered there, while eight shell-escalation-specific contracts had no remaining equivalent coverage.
  invariants: Shell escalation policy behavior, public API, production module layout and existing meaningful test coverage remain unchanged.
  prohibited_paths: No empty placeholder file, no deleting the test declaration merely to compile without proving coverage ownership, no production behavior/API change, no broad test move, no warning suppression, and no bundling protocol/state/MCP failures.
  expected_shape: Rename the declaration to a current-owner `shell_escalation_tests.rs` module and restore only the eight lost shell-escalation contracts; leave policy-service-owned coverage with permissions-service and make restored path fixtures platform-neutral.
  regression_matrix: Sandboxing-api all-target check and full tests; exact missing-path/declaration search; relevant shell escalation tests nonzero if present; workspace all-target progress beyond this crate with next independent failure recorded; target rustfmt; `git diff --check`; fixed reviewer Pass.
  next_action: Complete. This test-only coverage restoration requires no Runtime Capsule delivery.
  validation: Full module-tree/repository/history audit traced the orphan to `e5159b3e5a`. The old 519-line file contained eight shell-escalation contracts plus policy parsing/evaluation cases whose current owner is permissions-service; the latter owner retains tests for shell parsing, additional permissions and host-executable policy behavior. Owner restored the eight otherwise-lost shell contracts rather than deleting the declaration or creating an empty placeholder. Fixed reviewer first found that inherited `/tmp` fixtures lost their former Unix-only boundary; owner changed them to platform-native absolute paths derived from `std::env::temp_dir()`, and the same reviewer then returned Pass with no remaining findings. Owner and canonical `cargo check --manifest-path codex-rs/Cargo.toml -p codex-sandboxing-api --all-targets` passed. Owner and canonical `cargo test --manifest-path codex-rs/Cargo.toml -p codex-sandboxing-api` passed. Owner and canonical filtered test listing reported exactly eight `shell_escalation::tests` tests, proving nonzero restored coverage. Exact search found only the new `shell_escalation_tests.rs` declaration and no stale `policy_engine_tests.rs`; `git diff --check` passed. Target rustfmt reported no diff for the new test file, but the combined check remained nonzero because `shell_escalation.rs` has pre-existing import-order differences and stable rustfmt cannot apply the workspace unstable `imports_granularity` setting; no unrelated production formatting was bundled. Workspace all-target advanced beyond sandboxing-api, retained the independent app-server-protocol unused-import warning, then failed in independently scoped state tests on missing `StateRuntime` imports and ambiguous `assert_eq` macros; none were bundled. Existing user artifacts remained untouched.
  commit: owner `ce606154e`; owner progress `70b58bda8`; canonical merge `70b58bda8`.

- id: code-health-77-config-requirements-network-permission-test-owner
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `fix/code-health-77-config-requirements-network-permission-test-owner`
  task_type: backend_test_compile_contract_fix
  depends_on: canonical code base `2733502ad`; staged from `2f46091465be4dd076370433675b7debc8960fc9`; independent of pending code-health-71 Windows-only branch
  files: `codex-rs/config-requirements/src/config_requirements.rs` five test-only direct owner imports
  base_commit: `2f46091465be4dd076370433675b7debc8960fc9`
  status: canonical_merged_complete
  design_intent: Restore config-requirements all-target compilation by making network permission tests reference the current owning types through the narrowest valid test import, without widening the production API or restoring obsolete ownership.
  current_problem_model: The split-core migration moved filesystem/network permission TOML types to `codex_config_permissions` while these tests continued relying on the former parent-module scope through `use super::*`. Initial diagnostics exposed the two container DTOs; the first post-fix all-target check then exposed the complete stale test-scope set: `FilesystemDenyReadPattern`, both network permission enums and both container DTOs.
  invariants: Network permission parsing, requirement enforcement, serialized config shape, production imports/API/visibility and test expectations remain unchanged.
  prohibited_paths: No new compatibility re-export solely for tests, no production visibility expansion, no schema/type duplication, no changing test expectations, no warning suppression, and no bundling later state-test or warning failures.
  expected_shape: Import the five moved types directly from their current `codex_config_permissions` owner inside `#[cfg(test)] mod tests`; leave production imports, existing crate-root re-exports, visibility, schema, constructions and expectations unchanged.
  regression_matrix: Config-requirements all-target check and full tests; exact missing-type/reference search; workspace all-target progress beyond this crate with next independent failure recorded; target rustfmt; `git diff --check`; fixed reviewer Pass.
  next_action: Complete. This test-only compile-contract fix requires no Runtime Capsule delivery.
  validation: Ownership/history audit confirmed all five missing symbols are declared by `codex_config_permissions`; `config-requirements` already deliberately re-exports the four public network permission types, so no production contract change was needed. Fixed reviewer returned Pass after the complete compiler diagnostic corrected the first-round assumption that enum imports were unnecessary. Owner and canonical `cargo check --manifest-path codex-rs/Cargo.toml -p codex-config-requirements --all-targets` passed. Owner and canonical `cargo test --manifest-path codex-rs/Cargo.toml -p codex-config-requirements` passed all 49 tests. Exact import/reference search confirmed five direct test-owner imports and unchanged uses; `git diff --check` passed. Target-file rustfmt check remains nonzero only for pre-existing unrelated whole-file ordering/blank-line differences, so no bulk formatting churn was introduced. Workspace `cargo check --quiet --manifest-path codex-rs/Cargo.toml --workspace --all-targets` advanced beyond config-requirements, retained the independent app-server-protocol `ExperimentalApi` unused-import warning, then failed in independently scoped state tests on missing `StateRuntime` imports and ambiguous `assert_eq` macros; those failures were not bundled. No explorer was needed for the bounded single-module ownership/history audit. Existing user artifacts remained untouched.
  commit: owner `2c0864e2b`; owner progress `9aa126a24`; canonical merge `9aa126a24`.

- id: code-health-76-memory-service-local-test-backend-owner
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `fix/code-health-76-memory-service-local-test-backend-owner`
  task_type: backend_test_compile_contract_fix
  depends_on: canonical `aceb0b1cebb116ac0fe8b28ea44bad1eac36631d`; independent of pending code-health-71 Windows-only branch
  files: `codex-rs/memory-service/src/mcp/local_tests.rs` two stale backend imports only
  base_commit: `aceb0b1cebb116ac0fe8b28ea44bad1eac36631d`
  status: canonical_merged_complete
  design_intent: Restore memory-service all-target compilation by making local MCP tests import result-limit constants from their current `mcp::backend` owner instead of a removed crate-root backend path.
  current_problem_model: Canonical workspace all-target check fails with two E0432 errors for `crate::backend::{DEFAULT_LIST_MAX_RESULTS, DEFAULT_SEARCH_MAX_RESULTS}`. Compiler resolution shows `crate::mcp::backend`; the owner must verify module visibility/history and ensure the stale imports are not evidence of a missing public re-export.
  invariants: Default list/search limits, local MCP search/list behavior, production module visibility and public memory-service API remain unchanged.
  prohibited_paths: No crate-root compatibility re-export solely for tests, no production visibility expansion, no changing limit values or assertions, no broad module move, no warning suppression, and no bundling unrelated protocol/MCP warnings.
  expected_shape: Audit the module move/history and current test owner, then update only the two stale test imports to the narrowest valid current path, or stop if a real production re-export contract is proven.
  regression_matrix: Memory-service all-target check; full memory-service tests; exact stale-path search; workspace all-target progress at least beyond memory-service (remaining independent warnings recorded separately); target rustfmt; `git diff --check`; fixed reviewer Pass.
  next_action: Complete. This test-only compile-contract fix requires no Runtime Capsule delivery.
  validation: Full `local_tests.rs` and `mcp/mod.rs` reads plus module/history audit proved the stale path originated when `3602a14ef4` moved the former standalone memories MCP crate under `memory-service::mcp` without updating two test imports. `mcp::backend` is the declared owner; memory-service crate root deliberately re-exports selected public types but not the default limit constants. Owner changed only the two imports to `crate::mcp::backend`, preserving constants, assertions, production visibility and API. Fixed reviewer returned Pass with no blockers or coverage gaps. Target-file rustfmt passed; owner and canonical `cargo check --manifest-path codex-rs/Cargo.toml -p memory-service --all-targets` passed; owner and canonical complete `cargo test --manifest-path codex-rs/Cargo.toml -p memory-service` passed; stale `crate::backend` search returned zero and exact current-owner imports remained; `git diff --check` passed. Workspace all-target check advanced beyond memory-service, retained the separately scoped app-server-protocol `ExperimentalApi` unused-import warning, then failed in independent state tests because `StateRuntime` is not imported and `assert_eq` is ambiguous. The first canonical recheck failed only because the filesystem ran out of space while creating Rust temp dirs; after safely cleaning reproducible Cargo targets, the exact canonical check and test command passed. No local AGENTS.md exists in the repository/path hierarchy beyond the supplied workspace instructions. No explorer was needed for the bounded single-module ownership audit. Existing user artifacts remained untouched.
  commit: owner `4da776c59`; owner progress `e1cd42d47`; canonical merge `e1cd42d47`.

- id: code-health-75-manual-compaction-summary-selection
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `fix/code-health-75-manual-compaction-summary-selection`
  task_type: backend_compaction_behavior_bugfix
  depends_on: canonical `3341b61973aae037838ffa634f5ab48e26e2ed75`; discovered during code-health-74 validation and reproduced unchanged at its base
  files: `codex-rs/thread-service/src/session/turn.rs` canonical assistant selection and `codex-rs/thread-service/src/session/tests/turn_flow.rs` compact history regression
  base_commit: `3341b61973aae037838ffa634f5ab48e26e2ed75`
  status: installed_effective
  design_intent: Restore a single authoritative compact summary when a provider response contains the intended summary message followed by unrelated extra assistant output, so lifecycle notification, persisted compact item and subsequent thread read all agree on the intended summary.
  current_problem_model: The nonzero integration test `thread_compact_start_triggers_compaction_and_returns_empty_response` mounts `MANUAL_COMPACT_SUMMARY`, then an extra assistant item `IGNORED_EXTRA`. Canonical and the pre-code-health-74 base both project `IGNORED_EXTRA` into the completed context-compaction marker, contradicting the test's explicit lifecycle/read contract. The leading hypothesis is that current compact response aggregation overwrites the selected summary with a later assistant item, but the owner must trace SSE response items through compact-service/thread-service/app-server projection before choosing a fix.
  invariants: Manual compact emits exactly one marker start and completion; streamed summary lifecycle remains ordered and uses the same selected summary; persisted compact history/model context/thread read agree; token usage and turn completion remain intact; auto compact and ordinary multi-message responses remain unchanged; extra provider output remains auditable if the typed history contract requires it but cannot replace the compact summary.
  prohibited_paths: No changing the expected summary to `IGNORED_EXTRA`, deleting the extra fixture events, matching literal text or item id, UI-only correction, raw-marker parsing, blanket first/last-message rule without tracing the compact protocol, broad response aggregation rewrite, or weakening lifecycle/read assertions.
  expected_shape: Trace the typed compact response owner and identify the semantic boundary that distinguishes the compact summary from later unrelated output. Apply the narrowest production or fixture-contract correction there, keep display/persisted/model-visible projections consistent, and add the minimal regression matrix for multiple assistant items. If the provider contract truly defines the last item as summary, stop with authoritative evidence and propose a test/spec correction rather than guessing.
  regression_matrix: Exact failing manual compact test; a focused multiple-assistant-item selection test at the owning layer; adjacent manual project-agent-path and auto-compaction tests; compact persisted thread-read/model-context assertions; debug app-server build; relevant service tests; `git diff --check`; fixed reviewer Pass.
  next_action: None. The complete Runtime Capsule is installed effective.
  validation: Audit proved `run_sampling_request` selected the first projectable assistant item for the canonical display id but then overwrote its returned `canonical_assistant_message` on every later assistant completion. The fix gates canonical writes on projection ownership only when a display projection was requested, symmetrically for plan and non-plan completion; ordinary turns retain latest-assistant behavior, per-request compact follow-ups still replace the prior canonical only with `Some`, checkpoint recovery still restores a committed canonical, and raw provider items remain unchanged until compact history replacement. The existing owning regression already supplied commentary, intended summary and trailing extra; it now also asserts the compacted model-visible raw history contains the intended summary exactly once and excludes the trailing extra. Fixed reviewer approved the production diff and the strengthened regression in two rounds with no blockers or remaining coverage gaps. Owner tests passed nonzero: owning staged compact 1/1; exact app-server manual compact 1/1; manual project-agent-path 1/1; auto compact lifecycle 1/1; compact follow-up latest-canonical 1/1; recoverable checkpoint continuation 1/1. PM reviewed and merged by Git, then reran canonical owning staged compact 1/1, exact app-server manual compact 1/1, compact follow-up latest-canonical 1/1, checkpoint continuation 1/1, and debug app-server build successfully. One initial PM filter for the follow-up test selected zero tests; PM resolved the canonical name with `--list` and reran the correct exact test nonzero. Target-file rustfmt check and `git diff --check` passed. Full-workspace `cargo fmt --check` remains blocked only by pre-existing unrelated formatting differences in agent-runtime and analytics; it made no changes. Existing untracked `apps/root-worker-prototype/artifacts/` remained untouched.
  installed_delivery: Complete schema-v2/293-entry Runtime Capsule `sha256:756441c5a2308787f8a9025f51740e911a37b0a16af623b1145997851102c983` built from canonical source commit `570049955435794eeefabe7367f51632fb45b7a3`; restart `call_de6860f50fdc4de986a337e5b20d5a9f` returned `committed_active`. Launcher control revision 325240 reports matching externalCurrent/selected/activeLaunch release, running payload PID 6675 and app-server PID 6679, pendingSelection null and lastFailure null. The active goal retained the same thread/objective and remained active across restart with usage accounting advancing. The exact multiple-assistant compact contract is covered by the canonical app-server and owning-layer regressions; no safe installed provider harness was available to inject the synthetic multi-item response, so installed acceptance is release/process/control identity rather than a fabricated live provider response.
  commit: owner `8f0e68221`; owner progress `7944ed090`; canonical merge `993d917cf6`.

- id: code-health-74-app-server-compaction-test-completion-owner
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `cleanup/code-health-74-app-server-compaction-test-completion-owner`
  task_type: backend_test_state_cleanup
  depends_on: canonical `7b3322f419a9fe0d9e98bd42fb12275eb47635de`; independent of pending code-health-71 Windows-only branch
  files: `codex-rs/app-server/tests/suite/compaction.rs` manual compact lifecycle loop only
  base_commit: `7b3322f419a9fe0d9e98bd42fb12275eb47635de`
  status: canonical_merged_complete
  design_intent: Make the terminal context-compaction notification owned by the event loop result instead of a preinitialized optional sentinel whose initial assignment is unobservable.
  current_problem_model: Canonical app-server all-target check passes with exactly one first-party warning: `completed = None` is always overwritten by the terminal marker before any read, then immediately unwrapped after loop exit. The lifecycle vector, started marker and summary id retain independent optional state because they are populated earlier and validated separately.
  invariants: Notification filtering, exact summary lifecycle ordering, completed marker payload, turn completion wait and subsequent thread-read assertions remain unchanged.
  prohibited_paths: No warning suppression, assertion deletion, timeout/event-loop semantic change, helper extraction, production edit, unrelated compaction cleanup, or formatting churn.
  expected_shape: Return the completed marker directly from the loop with `break <item>` and delete only the obsolete sentinel assignment/write/expect, preserving every lifecycle assertion.
  regression_matrix: Exact `thread_compact_start_triggers_compaction_and_returns_empty_response`; adjacent manual/auto compaction tests if inexpensive; app-server all-target check with the warning absent; `git diff --check`; fixed reviewer Pass.
  next_action: None for this cleanup. The independently reproduced compact-summary mismatch is tracked as code-health-75.
  validation: The notification loop has exactly one value-producing exit: a successfully decoded `item/completed` notification whose item is `ContextCompaction`; the loop now returns that owned `ItemCompletedNotification` directly. Notification filters, independent started/summary-id state, exact lifecycle ordering, payload assertions, turn-completion wait and thread-read assertions are unchanged. Product diff is one test file, +3/-6. Fixed reviewer initially found a missing semicolon parse blocker; it was fixed and the same reviewer approved the corrected diff with no remaining findings or coverage gaps. The exact test ran nonzero but failed at its unchanged lifecycle assertion because the fixture produced trailing summary `IGNORED_EXTRA` instead of expected `MANUAL_COMPACT_SUMMARY`; a detached worktree at exact base `7b3322f41` reproduced the same failure, proving it is baseline behavior. PM accepted that non-attribution, merged by Git, reran canonical app-server all-target check with the target warning absent, and reran the adjacent manual project-agent-path and auto-compaction tests successfully. The baseline mismatch is not waived and is separately scoped as code-health-75. Target-file rustfmt, exact residual search and `git diff --check` passed. Existing untracked renderer artifacts remained untouched. Pure test cleanup requires no Capsule or runtime restart.
  commit: owner `9b28cae5f`; owner progress `6064815c7`; canonical merge `a9dea648f`.

- id: code-health-73-model-service-unused-timeout-alias
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `cleanup/code-health-73-model-service-unused-timeout-alias`
  task_type: backend_test_dead_surface_cleanup
  depends_on: canonical `3f1e683572eaa6bb246dd72360d4d0c61d506c0c`; independent of pending code-health-71 Windows-only branch
  files: `codex-rs/model-service/src/client/mod.rs` test-only `WEBSOCKET_CONNECT_TIMEOUT` alias and imports proven exclusive to it
  base_commit: `3f1e683572eaa6bb246dd72360d4d0c61d506c0c`
  status: canonical_merged_complete
  design_intent: Remove a zero-caller test-only timeout alias so model-service exposes no duplicate timeout owner and all-target checks remain warning-clean.
  current_problem_model: Canonical `cargo check -p model-service --all-targets` passes but reports exactly one dead-code warning at `client/mod.rs:207`. Exact full-repo search finds no caller of this model-service alias. `DEFAULT_WEBSOCKET_CONNECT_TIMEOUT_MS` in this module is referenced only by the alias; the parent `Duration` import remains active through child modules' `use super::*`. Provider configuration and thread-service test timeout ownership remain separate and active.
  invariants: Provider default timeout, configured websocket timeout, thread-service tests and all production ModelClient behavior remain unchanged.
  prohibited_paths: No replacement alias, warning suppression, production timeout change, deletion of provider/thread-service owners, broader client refactor, or formatting churn.
  expected_shape: Confirm history and feature/target graph, then delete only the zero-caller constant and imports proven orphaned, leaving imports with indirect child-module consumers intact.
  regression_matrix: Model-service all-target check with target warning absent; relevant model-service client tests or full library tests if inexpensive; debug app-server build only if unexpected production fallout appears; exact residual search; `git diff --check`; fixed reviewer Pass.
  next_action: None. Pure test dead-surface cleanup requires no Capsule or runtime restart.
  validation: Full tracked/hidden source, cfg/target/feature, generated-source and history audits proved the model-service alias has no caller; history shows it was mechanically copied from the already-zero-caller pre-split model-client alias. The first draft also removed `Duration`, but all-target check correctly exposed its indirect production consumers in `turn_session.rs` and `telemetry.rs` through `use super::*`; `Duration` was restored and the same fixed reviewer re-reviewed the corrected ownership. Final product diff is one file and six deletions: only the cfg(test) alias and its exclusive default-constant import. Model-service-api still owns configured/default timeout resolution, and thread-service still owns its active test alias and two callers. Fixed reviewer approved the corrected diff with no blocking findings or coverage gaps. Owner and canonical `cargo check --manifest-path codex-rs/Cargo.toml -p model-service --all-targets` passed with the target warning absent; owner and canonical full model-service lib tests passed 189/189. PM reviewed the corrected ownership, merged by Git and confirmed the same canonical gates. Exact model-service residual search returned zero, active external-owner search remained unchanged, and `git diff --check` passed. Existing untracked renderer artifacts remained untouched.
  commit: owner `546d09df5`; owner progress `b74302678`; canonical merge `381f30552`.

- id: code-health-72-thread-service-turn-cwd-test-ownership
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `refactor/code-health-72-thread-service-turn-cwd-test-ownership`
  task_type: backend_test_contract_cleanup
  depends_on: canonical `93137b5cce655894f940b3d189fa2866597f4156`; independent of pending code-health-71 Windows-only test branch
  files: the two thread-service tests currently reading or writing deprecated `TurnContext::cwd`, their narrow test fixtures, and no production path unless audit proves the replacement environment owner is inaccessible
  base_commit: `93137b5cce655894f940b3d189fa2866597f4156`
  status: canonical_merged_complete
  design_intent: Move the remaining test contracts from the deprecated shadow cwd field to the selected turn environment cwd that owns current runtime behavior, removing both compiler warnings without changing production semantics.
  current_problem_model: `cargo check -p thread-service --all-targets` reports exactly two deprecated-field uses: a direct write in `session/tests/context_and_history.rs:484` and a direct assertion in `thread/manager_tests.rs:1061`. The deprecation contract says the selected turn environment cwd is authoritative, but each test's intended behavior must be preserved rather than mechanically silencing the warning.
  invariants: Context/history project-root behavior, resumed/forked selected environment restoration, cwd normalization and existing environment selection semantics remain unchanged; tests must assert the same externally meaningful contract through the current owner.
  prohibited_paths: No `allow(deprecated)`, warning suppression, production behavior change, broad environment refactor, assertion deletion/weakening, direct replacement with another shadow copy, or bundling unrelated warnings.
  expected_shape: Trace each test's fixture and production read path, then update only the narrow test setup/assertion to construct or inspect the selected turn environment cwd. Delete the two deprecated test accesses and any helper made obsolete; if the current owner cannot be observed without production API expansion, stop with evidence rather than widening production solely for tests.
  regression_matrix: Both exact affected tests; their adjacent context/history and resume/fork environment tests; thread-service all-target check with both deprecation warnings absent; debug app-server build only if test-support/production code changes; exact residual deprecated-access search; `git diff --check`; fixed reviewer Pass.
  next_action: None. Test-only contract cleanup requires no app-server build, Capsule or runtime restart.
  validation: The compact fixture now supplies absolute cwd, workspace roots and instruction files through the existing pre-construction config closure, so SessionConfiguration, per-turn config and the resolved local environment share one authoritative cwd; all post-construction session/config/deprecated shadow-field mutations were deleted. The concurrent cold-resume test now reads the winning turn's resolved primary environment cwd while preserving persisted cwd and agent-path assertions. Product diff is two test files, +16/-18, with no production or test-support changes. Fixed reviewer `/self/owner_dev/reviewer` approved with no blocking findings or coverage gaps. Owner fully-qualified exact tests passed 1/1 each; the concurrent-resume test initially hit a test-thread stack overflow and passed unchanged with `RUST_MIN_STACK=16777216`. Adjacent fresh-compact tests passed 5/5 and the resume/fork environment test passed 1/1. PM reviewed the two ownership migrations, merged by Git, reran both exact canonical tests successfully, and reran `cargo check --manifest-path codex-rs/Cargo.toml -p thread-service --all-targets`; it passed with both target deprecation warnings absent and only the unrelated third-party future-incompatibility notice. Exact residual search and `git diff --check` passed. A target-file rustfmt check found only pre-existing formatting differences outside this diff in `context_and_history.rs`, so no bulk formatting was applied. Existing untracked renderer artifacts remained untouched.
  commit: owner `a57fb56ca`; owner progress `cd3bff845`; canonical merge `498d853d7`.

- id: goal-restart-auto-resume
  owner: /self/owner_main
  reviewer: /self/owner_main/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: `main`
  task_type: complex_runtime_lifecycle_bugfix
  depends_on: canonical `2bc493c3366517f8e09d36af741d483f1c3b76a1`; installed Runtime Capsule `sha256:8e4fcc60ba8562297d7ddce2ae242d9b628850c8c4fd857926c06e23bdc1dacc`
  files: cooperative Runtime Capsule shutdown/restart intent, thread/session goal interrupt persistence, app-server resume continuation and focused restart integration tests; goal UI and unrelated lifecycle refactors excluded
  base_commit: `2bc493c3366517f8e09d36af741d483f1c3b76a1`
  status: installed_effective
  design_intent: A cooperative complete Runtime Capsule restart is a recoverable lifecycle boundary, not a user cancellation. Preserve a durably active goal as active across teardown and let the existing resume continuation restart it after restore, while keeping explicit pause, user interrupt/cancel, completion and budget-limit semantics unchanged.
  current_problem_model: Before restart, `get_goal` for thread `01a162d1-ba7f-7e50-bc36-af9833dd56ce` reported the full objective, status `active`, tokensUsed `32605` and timeUsedSeconds `101`. Restart `call_6b8a6909712544678776cf2acdfc3fcd` completed `committed_active`, but the same thread/objective/counters restored with status `paused` and timeUsedSeconds `158`. Goal identity and accounting are durable; running and cold resume paths already call active-goal continuation. The leading hypothesis is that cooperative Runtime teardown currently reuses ordinary interrupted-turn handling, which calls `pause_active_thread_goal_for_interrupt`, and therefore persists the wrong status before restore.
  invariants: User cancel/interrupt pauses an active goal; explicit paused goals remain paused after restart and cannot be auto-continued; complete and budget-limited goals remain terminal; objective, thread identity and usage accounting stay continuous; restart continuation is idempotent and does not launch duplicate turns; ordered goal snapshot/replay remains intact.
  prohibited_paths: No blanket paused-to-active conversion on resume; no tool-name, UI-string, client-name or test-fixture special case; no weakening ordinary interrupt/cancel pause behavior; no fake UI-only state correction; no broad new persistence schema/state machine without evidence; no installing an intermediate Capsule that disables old recovery before the replacement works end to end.
  expected_shape: Trace the typed cooperative shutdown intent through Launcher/app-server/thread-service/session abort handling; make the narrowest existing-boundary change that prevents Runtime restart from being persisted as an ordinary goal-pausing interrupt, then reuse the existing active-goal resume/continue path. Prefer an existing typed restart/shutdown permit or reason; if the current boundary cannot express it, add only the smallest typed distinction and justify it.
  regression_matrix: Ordinary user interrupt/cancel still persists paused; explicit pause survives a two-process/server restart as paused; an active goal survives a real app-server/runtime restart as active and continues once; idle/running and cold/loaded resume paths do not duplicate continuation; complete and budget-limited goals do not reactivate; objective/thread ID/token/time counters remain continuous; focused goal/session/manager tests, the existing app-server dual-process restart harness, and debug app-server build pass.
  next_action: None.
  validation: Installed reproduction above ruled out activation failure. Owner traced the duplicate teardown abort and fixed it by carrying existing `RuntimeRestartInterrupted` through active and idle `RuntimeRestartPrepare`; ordinary Shutdown/channel-close remain `Interrupted`, with no new goal state/schema. Fixed reviewer completed multiple rounds and returned Pass. Owner and canonical reruns passed `runtime_restart_preserves_idle_active_goal_and_usage`, dual-app-server `runtime_restart_preserves_and_continues_active_goal_once`, and debug app-server build; paused-goal resume tests also passed in owner validation. Canonical merged tool-service tests pass 109/109. Complete schema-v2/293-entry darwin-arm64 Capsule `sha256:41f5f77f6eadace3d9a5e956f217f2c5ab788415243304efbd55ac1bd57ecab2` passed deep/strict signature verification. Restart `call_8b9c2490e1564e6fad0bdc5943616d2c` completed `committed_active`; control revision 314970 reported matching externalCurrent/selected/activeLaunch/payload release, running payload PID 97213 and app-server PID 97219, with no failure. The old-version reproduction goal retained the same thread ID/objective/tokens/time and correctly remained `paused`, proving restart does not blanket-reactivate paused state. The user then resumed the same goal and requested a second installed restart. Before `call_180a59c98f414938b0480bfba463a32c`, thread `01a162d1-ba7f-7e50-bc36-af9833dd56ce` was `active` with tokens `151624`, time `184s`, payload PID 97213. After `committed_active`, the same thread/objective remained `active`, tokens advanced to `270528`, time to `199s`, and the current turn continued automatically. Control revision 315023 reports the same release across current/selected/active, phase running, new payload PID 4333 and app-server PID 4337, with no failure. This is the installed black-box active→restart→active acceptance.
  commit: `6fcaecbc7 fix(runtime): preserve active goals across capsule restart`; canonical merge base `a45fd35afb`; delivery record `f2dea3256`

- id: code-health-36-app-server-listing-dead-surface
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `code-health-36-app-server-listing-dead-surface`
  task_type: backend_code_health
  depends_on: canonical `e250f6e58`
  files: app-server thread listing/read private helpers and directly affected focused tests; public thread protocol, thread-store behavior and live runtime contracts excluded
  base_commit: `e250f6e58`
  status: installed_effective
  design_intent: Remove or narrow app-server listing/read compatibility surface that the merged canonical debug build proves is no longer owned by a production caller, so the module exposes only current authoritative projection paths.
  current_problem_model: Canonical validation repeatedly reports private dead-code warnings for `ThreadRequestProcessor::live_current_turn_snapshot`, `is_missing_thread_history_error`, and `ThreadReadViewError::Unsupported`. These may be obsolete remnants after live snapshot/listing boundary migrations, but warning presence alone is not deletion proof. The owner must map production/test references and the current replacement path before editing.
  invariants: Preserve `thread/list(useStateDbOnly=true)` state-DB trust, loaded/running authoritative live snapshots, unloaded/cold persisted history authority, compact/display facts, source/cwd filtering and pagination, rollback/recovery behavior, provider-neutral runtime boundaries and public protocol/API.
  prohibited_paths: No broad warning suppression; no deleting tests merely to remove references; no restoring broad registry/facade; no live/persisted fallback or merge reintroduction; no schema/protocol change; no opportunistic lifecycle/restart changes; no bulk formatting.
  expected_shape: Audit the three warned symbols plus their current replacement callers, then remove genuinely dead private code and its now-unreachable error mapping/tests, or narrow test-only support behind the correct boundary. If any symbol is an intentional near-term hook or public compatibility requirement, leave it and select a stronger adjacent private listing/read cleanup with evidence. The tranche must delete or materially narrow an old ownership path, not just add `allow(dead_code)`.
  regression_matrix: Focused app-server thread list/read/live snapshot tests; state-db-only versus rollout-backed listing; loaded/running versus cold read; rollback/recovery tests if touched; debug app-server build must remove the targeted warnings without new warnings; `git diff --check`; fixed reviewer Pass.
  next_action: None. This backend-only private dead-surface cleanup is recorded for batching with a later Runtime Capsule because no installed-state behavior changed.
  installed_delivery: canonical merge `3bb3bc20e`; Runtime Capsule `sha256:388d80364cd259241ae43b1d6d8b6a323e4932930df47b7a90d6487e6b0fa9f8`; restart `call_497421e9addf43ac9cf8a3627d8fb989`.
  validation: Reference/history audit proved all three warned symbols had no production or test caller. `live_current_turn_snapshot` and `is_missing_thread_history_error` belonged to the old live/persisted merge and fallback introduced by `04ce48691`; `cc58289b7` replaced loaded/running reads with authoritative `live_thread_display_snapshot` and left their definitions behind. `ThreadReadViewError::Unsupported` was constructed only by two likewise uncalled rollout-era history error adapters; active list/resume/archive unsupported mappings remain owned by `unsupported_thread_store_operation`. Owner deleted those five definitions and, after the first compile exposed a newly dead terminal snapshot cache, removed its field/getter/writes and obsolete direct test; `last_terminal_turn_id`, active snapshot, state-DB-only list, cold persisted reads, filters/pagination and public/runtime contracts are unchanged. Fixed reviewer returned Pass twice. Focused `thread_list_state_db_only`, `thread_read_loaded_include_turns_uses_live_history_without_rollout_path`, `thread_read_cold_replay_preserves_compact_identity_and_typed_summary`, `thread_turns_list_reads_store_history_without_rollout_path`, and `thread_read_without_turns_reports_active_loaded_turn` tests passed. `cargo build --manifest-path codex-rs/Cargo.toml -p app-server --bin app-server` passed with the three target warnings and the temporary terminal snapshot warning absent; only pre-existing unrelated warnings remain. PM merged by Git and reran loaded authoritative-live plus cold compact/persisted focused tests on canonical; both passed and the target warnings remained absent. `git diff --check` passed.
  commit: owner `c8aa05577`; owner progress `0bf3e3b04`; canonical merge `3bb3bc20e`

- id: code-health-37-app-server-activity-projection-dead-surface
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `code-health-37-app-server-activity-projection-dead-surface`
  task_type: backend_code_health
  depends_on: canonical `5a7b890ba`
  files: app-server thread read activity projection private helpers and directly affected focused tests; active command public/display contract, live snapshots, terminal UI and protocol excluded
  base_commit: `5a7b890ba`
  status: installed_effective
  design_intent: Remove or correctly relocate the next coherent warning-backed private surface after listing authority cleanup, while preserving the authoritative active-command projection and typed terminal/display facts.
  current_problem_model: Canonical app-server tests/build now expose three pre-existing warnings in `thread_read_activity_projection.rs`: `apply_live_active_command_items_from_active_turn`, `active_command_items_from_live_turn`, and `collect_command_execution_exit_notification_ids`. They may be obsolete production helpers retained only by unit tests after live display snapshot migration, but the tests may also encode a still-required projection contract. Warning evidence alone is insufficient.
  invariants: Preserve loaded `thread/read` active command items, command execution/output/exit ordering, wait-command projection, terminal replay, compact/display typed facts, reload behavior and provider-neutral live snapshot ownership.
  prohibited_paths: No `allow(dead_code)`; no deleting behavior tests unless their production subject is proven removed and replacement coverage is named; no UI masking; no schema/protocol changes; no reconstruction from raw markers; no reintroducing live/persisted merges or terminal caches; no broad module rewrite.
  expected_shape: Map all three functions, their tests, historical production callers and current replacement path. If the whole chain is obsolete, delete it and obsolete tests with proof; if tests protect current behavior through an inaccessible helper, move the tests to the real owner or expose only the narrowest test-support boundary. Prefer pure deletion/narrowing. Stop with a design note if current production behavior lacks equivalent coverage.
  regression_matrix: Existing activity-projection unit tests mapped to current production owner; loaded active command/read integration; command execution exit notification filtering; wait/final command semantics; debug app-server build with target warnings gone and no new warnings; `git diff --check`; fixed reviewer Pass.
  next_action: Batch into a later complete Runtime Capsule; no immediate installed-state behavior acceptance is required for this private dead-surface deletion.
  installed_delivery: canonical merge `2ffd9a938`; Runtime Capsule `sha256:388d80364cd259241ae43b1d6d8b6a323e4932930df47b7a90d6487e6b0fa9f8`; restart `call_497421e9addf43ac9cf8a3627d8fb989`.
  validation: Reference/history/current-owner audit proved the three warned helpers had no production callers and only four tests exercised the obsolete active-`Turn` facade. The authoritative loaded/running owner is `project_thread_from_runtime_snapshots`, which projects typed `LiveThreadDisplaySnapshot.items` into display turns and then reconciles active commands from the same rollout snapshot. Owner deleted the obsolete helper chain and migrated its four contracts to that real owner using typed `ExecCommandBegin`, `CommandExecutionNotificationCompleted`, and completed agent-message rollout events; the existing wait-command overlay test now remains scoped to its actual persisted/live turn overlay subject. Fixed reviewer found a process-id fixture mismatch and then an untyped cross-turn message that projection would overwrite; both were corrected, and final review passed with no blockers. Focused tests passed: `rollout_active_command_items` (3/3), `command_exit_notification_completes_cross_turn_command_and_clears_stale_active_item` (1/1), and `live_wait_command_turn_snapshot_overlays_persisted_turn_without_command_items` (1/1). `thread_shell_command_uses_existing_active_turn` compiled in 1.56s but its test binary stalled for 8m49s with the app-server child idle and no assertion/error output; owner collected the exact process tree and terminated only that Cargo/test/app-server tree with SIGTERM. Because the production diff only removes three proven-uncalled helpers and the integration does not call them, this is classified as a pre-existing harness stall rather than evidence of a target regression, while remaining explicitly unpassed. `cargo build --manifest-path codex-rs/Cargo.toml -p app-server --bin app-server` passed; the three target warnings are absent and only pre-existing unrelated warnings remain. Target-symbol `rg` returned no matches and `git diff --check` passed. PM merged by Git, reran the three rollout-owner tests (3/3) and debug app-server build on canonical; both passed and the target warnings remained absent.
  commit: owner `914da28e5`; owner progress `1b65dc1c4`, `8f95ea977`; canonical merge `2ffd9a938`

- id: code-health-38-thread-service-test-helper-boundary
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `code-health-38-thread-service-test-helper-boundary`
  task_type: backend_code_health
  depends_on: canonical `3a63a7fc1`
  files: thread-service session/thread-manager private or test-support helpers and directly affected tests; public runtime traits, production thread spawn/turn semantics and protocol excluded
  base_commit: `3a63a7fc1`
  status: installed_effective
  design_intent: Stop compiling test-only thread/session construction hooks into the production library, or delete them if obsolete, so production ownership reflects only real runtime callers while tests use an explicit narrow support boundary.
  current_problem_model: Canonical app-server debug build reports `Session::new_turn_with_sub_id` and `ThreadServiceState::spawn_thread` as dead production methods. They may be test-only helpers compiled into the normal library, obsolete wrappers around current creation APIs, or intentional hooks. The owner must prove their call/feature graph before editing.
  invariants: Preserve production root/subagent thread creation, configured turn context and sub-id assignment, test-support feature consumers, external/native provider separation, active goal/restart behavior and existing test fixture ergonomics needed outside the crate.
  prohibited_paths: No `allow(dead_code)` without current production-hook evidence; no public API/protocol/runtime trait churn; no changing spawn/turn behavior; no moving helpers behind `cfg(test)` if integration tests or `test-support` feature consumers require them; no weakening/deleting behavior tests; no broad manager/session refactor.
  expected_shape: Map production, unit, integration and `test-support` feature references for both methods plus their current replacement APIs. Delete obsolete wrappers or move them to the narrowest valid `cfg(any(test, feature = \"test-support\"))`/test support owner. If either is intentionally production-facing, retain it with evidence and choose an adjacent proven test-helper leakage cleanup.
  regression_matrix: Exact helper consumers; thread manager creation/spawn tests; turn context/sub-id tests; external/native relevant fixtures; `cargo test -p thread-service` focused filters; debug app-server build with target warnings absent and no new warnings; `git diff --check`; fixed reviewer Pass.
  next_action: Batch into a later complete Runtime Capsule with code-health-36/37.
  installed_delivery: canonical merge `78c0c26c7`; Runtime Capsule `sha256:388d80364cd259241ae43b1d6d8b6a323e4932930df47b7a90d6487e6b0fa9f8`; restart `call_497421e9addf43ac9cf8a3627d8fb989`.
  validation: Full-repo reference and Cargo-feature audit found `Session::new_turn_with_sub_id` has ten callers, all inside thread-service `cfg(test)` unit-test modules; because it is `pub(crate)`, external integration and `test-support` consumers cannot call it. Production submission owns the settings lock and calls the retained `new_turn_with_sub_id_locked`. History shows the wrapper came from old core and `5e11bef8cb` split the locked implementation while adding persisted run-configuration serialization. Owner therefore gated only the wrapper with `cfg(test)`. `ThreadServiceState::spawn_thread` has two callers, both user-shell fixture methods already gated by `cfg(any(test, feature = "test-support"))`; `thread_service::test_support` exposes those methods to `core-test-support`, while production root/start/resume/fork/subagent materialization uses retained `spawn_thread_with_source` or production wrappers. Owner applied the same test-support cfg to this wrapper. Fixed reviewer returned Pass with no P0/P1/P2 or coverage gap. `cargo test --manifest-path codex-rs/Cargo.toml -p thread-service turn_environments` passed; `new_turn_refreshes_managed_network_proxy_for_sandbox_change` passed; and `cargo check --manifest-path codex-rs/Cargo.toml -p thread-service --features test-support` passed. `concurrent_cold_resume_of_same_thread_id_cannot_materialize_two_paths` initially overflowed the default test-thread stack, then passed with `RUST_MIN_STACK=16777216`, proving a harness stack limit rather than target regression. `resume_and_fork_do_not_restore_thread_environments_from_rollout` failed twice, including with the larger stack, at its pre-existing hosted `image_generation` expectation on line 1425; the two-line cfg-only diff does not alter this behavior or code path, so the failure remains explicitly unpassed and out of scope. `cargo build --manifest-path codex-rs/Cargo.toml -p app-server --bin app-server` passed with both target warnings absent and no new warnings; only pre-existing runtime-launcher/linker warnings remain. `git diff --check` passed and the code diff is exactly two cfg annotations. PM merged by Git and reran the `test-support` feature check plus normal debug app-server build on canonical; both passed, and the target methods are absent from the production build warnings.
  commit: owner `c53d3deea`; owner progress `9654bf191`, `f4b17c225`; canonical merge `78c0c26c7`

- id: code-health-39-runtime-launcher-platform-helper-boundary
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `code-health-39-runtime-launcher-platform-helper-boundary`
  task_type: backend_code_health
  depends_on: canonical `15bdc5e56`
  files: runtime-launcher capsule/process private helpers, platform cfg/test-support boundaries and focused tests; launcher state machine, manifest schema, supervision behavior and activation semantics excluded
  base_commit: `15bdc5e56`
  status: installed_effective
  design_intent: Clarify why nine runtime-launcher filesystem/process helpers compile as dead on the current target, deleting obsolete paths or narrowing platform/test boundaries without weakening Capsule verification or process supervision.
  current_problem_model: Canonical app-server builds consistently report dead-code warnings for capsule helpers `remove_external_capsule`, `read_stable_regular_file`, `require_symlink`, `reject_path_xattrs`, `reject_xattr_count` and process helpers `current_process_identity`, `current_parent_identity`, `terminate_and_observe_empty`, `terminate_identity_and_observe_empty`. Some may be test-only, cross-platform-only, legacy public wrappers, or intentionally retained supervision hooks. They cannot be bulk-deleted or allowed without a target/caller/history map.
  invariants: Preserve schema-v2 manifest verification, stable file/symlink/xattr rejection, external current/previous rotation and rollback, exact process identity, cooperative observed-empty shutdown, descendant cleanup, PID reuse safety and macOS/Linux behavior.
  prohibited_paths: No broad `allow(dead_code)`; no weakening fail-closed verification or supervision; no manifest/control schema changes; no activation/restart behavior change; no deleting non-current-platform code merely because macOS does not call it; no unsafe cfg that breaks Linux/Windows builds; no owner Capsule/restart.
  expected_shape: Map each warning across production/tests/features/targets and git history. Group only helpers sharing one ownership cause. Delete obsolete wrappers, move test-only code to test support, or add precise target cfg where the opposite platform owns it. If a helper is an intentional public/near-term hook, leave it with evidence and select a smaller coherent subset. Stop before any lifecycle semantic change.
  regression_matrix: runtime-launcher capsule verification and process supervision focused tests; current macOS build/tests; target-aware compile checks feasible locally; manifest/signature/rotation behavior unchanged; debug app-server build target warnings removed only for accepted subset; `git diff --check`; fixed reviewer Pass.
  next_action: Batch into a later complete Runtime Capsule with code-health-36/37/38.
  installed_delivery: canonical merge `39ef57aa6`; Runtime Capsule `sha256:388d80364cd259241ae43b1d6d8b6a323e4932930df47b7a90d6487e6b0fa9f8`; restart `call_497421e9addf43ac9cf8a3627d8fb989`.
  validation: Nine-symbol target/caller/history audit split the warnings into two ownership groups. Selected platform-fallback group: `read_stable_regular_file` and `require_symlink` are called only by the non-Linux/macOS pathname tree verifier, while Linux/macOS use fd-bound `read_stable_regular_file_from_open_file` and `verify_symlink_at`; both helpers are now compiled only on fallback targets. `reject_path_xattrs` is likewise pathname-fallback-only, so its uncalled Linux/macOS variants were deleted while the fallback no-op remains. `reject_xattr_count` is used only by Linux fd/symlink xattr probes and is now Linux-only; macOS retains `read_and_reject_macos_xattrs`. Unselected direct-supervision migration group remains unchanged: `remove_external_capsule` became uncalled when `fc1aa8a686` replaced per-record removal with digest GC; `current_process_identity` / `current_parent_identity` are obsolete convenience observers beside direct `ProcessIdentity::observe`; `terminate_and_observe_empty` is superseded by reporter-backed cleanup; `terminate_identity_and_observe_empty` is superseded by tree cleanup. Deleting those five would be a separate ownership/lifecycle tranche. Fixed reviewer returned Pass with no P0/P1/P2 and confirmed macOS/Linux fail-closed fd paths, fallback Unix behavior, schema-v2, manifest/signature, rotation and supervision remain unchanged. `cargo test --manifest-path codex-rs/Cargo.toml -p runtime-launcher capsule::tests` passed 19/19; `process::tests` passed 5/5; native `cargo check ... -p runtime-launcher --target aarch64-apple-darwin` passed. Only that native target is installed, so no unsupported cross-target success is claimed. Debug app-server build passed and warning count fell exactly from nine to the five intentionally unselected wrappers, with no new warnings. PM merged by Git and ran the full canonical runtime-launcher suite: 79 tests passed, with exactly the five intentionally unselected warnings remaining. `git diff --check` passed.
  commit: owner `2e5a1235d`; owner progress `b4efc5636`, `3a4697762`; canonical merge `39ef57aa6`

- id: code-health-40-runtime-launcher-direct-supervision-wrappers
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `code-health-40-runtime-launcher-direct-supervision-wrappers`
  task_type: backend_code_health
  depends_on: canonical `84d4fa6c9`
  files: runtime-launcher obsolete cleanup/process convenience wrappers and focused tests; supervision state machine, reporter evidence, manifest/control schema and activation excluded
  base_commit: `84d4fa6c9`
  status: installed_effective
  design_intent: Finish the separately identified direct-supervision ownership cleanup by removing only wrappers whose caller vanished in the migration, leaving evidence-producing and tree-aware supervision primitives as the sole owners.
  current_problem_model: Five warnings remain: `remove_external_capsule`, `current_process_identity`, `current_parent_identity`, `terminate_and_observe_empty`, and `terminate_identity_and_observe_empty`. Prior audit indicates their callers disappeared around `fc1aa8a686`, replaced respectively by digest GC, direct `ProcessIdentity::observe`, reporter-backed cleanup, and identity-tree cleanup. Because these functions sit beside safety-critical supervision code, each replacement and all historical/test callers must be re-proven before deletion.
  invariants: Preserve artifact GC/current/previous rotation, exact PID/start identity, tracked reporter evidence, process-tree termination, descendant observation, PID reuse and cooperative observed-empty results.
  prohibited_paths: No change to reporter/tree implementations or call ordering; no `allow(dead_code)`; no schema/control/manifest/activation/restart change; no deletion of public or cross-crate API without visibility proof; no cleanup behavior simplification; no owner Capsule/restart.
  expected_shape: Revalidate each wrapper's visibility, caller/history and replacement. Delete only zero-caller convenience wrappers; retain all underlying implementations and tests, adding no new abstraction. If any wrapper has feature/target consumer or semantic difference not covered by the replacement, leave it and narrow the tranche.
  regression_matrix: Full runtime-launcher tests; focused GC/rotation and process supervision/tree/reporter/PID reuse tests; debug app-server build with selected warnings absent and no new warnings; exact symbol search; `git diff --check`; fixed reviewer Pass.
  next_action: Build and activate one complete Runtime Capsule containing code-health-36 through code-health-40.
  installed_delivery: canonical merge `da0b0adff`; Runtime Capsule `sha256:388d80364cd259241ae43b1d6d8b6a323e4932930df47b7a90d6487e6b0fa9f8`; restart `call_497421e9addf43ac9cf8a3627d8fb989`; control revision 316655 matched current/selected/active, phase running, payload PID 22715 and app-server PID 22719 with no failure; active goal identity persisted and usage advanced across restart.
  validation: Revalidation proved all five functions are zero-caller convenience wrappers: `capsule` and `process` are crate-private modules, none of the functions is re-exported from `lib.rs`, runtime-launcher has no feature-gated consumer surface, and full-repo exact search found definitions only across production/tests/targets. History shows `remove_external_capsule`, `current_process_identity`, `terminate_and_observe_empty`, and `terminate_identity_and_observe_empty` lost their callers in `fc1aa8a686` when hidden-guard supervision was replaced by direct payload supervision; `current_parent_identity` had no caller since its `b97cc33618` introduction. Current ownership remains unchanged: safe-boundary artifact GC protects external current/previous, selected, active and pending digests before calling the same digest remover; known-PID reads call `ProcessIdentity::observe`; direct cleanup calls `terminate_and_observe_empty_with_reporter` and durably reports tracked descendants; legacy cleanup calls `terminate_identity_tree_and_observe_empty`. No caller was rewired, so deletion does not assume drop-in semantic equivalence. Fixed reviewer returned Pass with no P0/P1/P2 or coverage gap and confirmed `CooperativeObservedEmpty`, PID reuse, reporter, tree and GC semantics are untouched. Full `cargo test --manifest-path codex-rs/Cargo.toml -p runtime-launcher` passed 79/79. Focused `gc_` passed 5/5; `observed_empty` passed 5/5; `direct_cleanup_persists_its_final_descendant_snapshot` passed 1/1; `process::tests` passed 5/5. Debug app-server build passed with all five target warnings absent and no new Rust warnings; only the pre-existing linker message remains. Exact target-symbol search returned no matches and `git diff --check` passed. PM merged by Git and reran the full canonical launcher suite (79/79) plus debug app-server build; both passed with all five target warnings absent. Code change is deletion-only across two files, 81 lines.
  commit: owner `64a7f60d5`; owner progress `6ea05d727`, `6001b4a53`; canonical merge `da0b0adff`

- id: code-health-41-app-server-release-main-boundary
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `code-health-41-app-server-release-main-boundary`
  task_type: backend_code_health
  depends_on: canonical `90955ca70` after installed delivery of code-health-36 through 40
  files: app-server binary main release/debug cfg imports/constants and focused startup/config tests; managed-config behavior, plugin startup semantics and public CLI excluded
  base_commit: `90955ca70`
  status: installed_effective
  design_intent: Align app-server main imports and managed-config constants with the exact cfg branches that own them, eliminating release-only dead surface without changing startup behavior.
  current_problem_model: The complete release Capsule build succeeds but reports release-only warnings for unused `PluginStartupTasks`, `MANAGED_CONFIG_PATH_ENV_VAR`, and `DISABLE_MANAGED_CONFIG_ENV_VAR` in `app-server/src/main.rs`; the normal debug build did not expose them. They may belong only to debug/test/plugin-enabled branches or reveal a cfg mismatch. The owner must trace their release/debug/feature consumers before changing cfg.
  invariants: Preserve packaged app-server startup, plugin startup task execution where enabled, managed-config env behavior, disable override, CLI/listen/mobile setup and debug/test coverage.
  prohibited_paths: No behavior deletion because release warns; no broad `allow`; no managed-config or plugin semantic change; no public CLI/protocol change; no release profile feature change; no unrelated main refactor.
  expected_shape: Map each symbol to its compile-time branches and callers. Move imports/constants into the owning module/branch or apply the narrowest correct cfg. If a release path should actually consume the symbol but does not, stop with evidence rather than hiding the warning.
  regression_matrix: Debug and release app-server builds; managed-config env focused tests; plugin startup tests/compile path; packaged invocation assumptions; `git diff --check`; fixed reviewer Pass.
  next_action: None.
  installed_delivery: canonical merge `7cc28e59a`; complete Runtime Capsule `sha256:5a178f00de4cbe5a2927aef14fe67e08834ee876355571884de5e4a963fb00b2` built from canonical `8c1b7e7e3`; restart `call_2186e55b353843b9be5573c8a2499b88` committed active.
  validation: Release/debug cfg and history audit proved all three warnings are debug-only surface leakage rather than missing release behavior. `PluginStartupTasks` is referenced only by the `debug_assertions` hidden test flag that changes `AppServerRuntimeOptions::default()` from `Start` to `Skip`; release still passes default `Start` into the unchanged message-processor startup path. `MANAGED_CONFIG_PATH_ENV_VAR` and `DISABLE_MANAGED_CONFIG_ENV_VAR` are referenced only inside debug env blocks; release helpers deliberately return `None`/`false`, selecting `LoaderOverrides::default()` and normal host managed config. This matches `7ecd0dc9b3`, which intentionally stopped honoring the managed-config path env in production, and `ac2bffa443`, which introduced the debug plugin test hook. Owner added `cfg(debug_assertions)` only to the import and two constants. Fixed reviewer returned Pass with no P0/P1/P2 or coverage gap and confirmed release plugin startup, release managed config and debug hooks remain intact. Debug app-server build passed. Focused `strict_config_rejects_unknown_config_fields_for_standalone_app_server`, `config_read_includes_system_layer_and_overrides`, and `app_server_startup_remote_plugin_sync_runs_once` tests each passed. Full release app-server build passed; an immediate incremental release rebuild completed with none of the three target warnings and only the workspace future-incompatibility note. PM merged by Git and reran both canonical debug and release app-server builds; both passed, the three target warnings were absent, and only the existing linker/future-incompatibility notices remained. `git diff --check` passed; code diff is one file and three cfg annotations. The final Capsule packaging rebuilt the renderer and release app-server, verified the copied manifest hashes and deep/strict app/helper signatures, and staged release `sha256:5a178f00...`. Installed control revision 320166 reports matching externalCurrent/selected/active release, phase running, payload PID 55948, app-server PID 55952, pending selection null and last failure null. The active goal retained thread/objective identity and remained active with usage advancing across restart.
  commit: owner `4ff8d0110`; owner progress `79c57f23b`, `12d629e75`; canonical merge `7cc28e59a`

- id: code-health-42-thread-service-resume-fork-fixture
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `code-health-42-thread-service-resume-fork-fixture`
  task_type: backend_test_infrastructure_cleanup
  depends_on: canonical `7cc28e59a`
  files: thread-service resume/fork test fixture setup, hosted image-generation expectation and directly related test support; production resume/fork behavior excluded unless evidence proves a real bug
  base_commit: `f5b0303ae`
  status: canonical_merged_complete
  design_intent: Restore deterministic direct coverage for resume/fork environment restoration by removing unrelated hosted image-generation fixture leakage from the test, without weakening the assertion or masking a production failure.
  current_problem_model: During code-health-38 validation, `resume_and_fork_do_not_restore_thread_environments_from_rollout` failed twice, including with a larger test stack, at `manager_tests.rs:1425` because an `image_generation` expectation was unmet before the target environment assertions. The two-line cfg tranche did not touch this path. The failure may be shared fixture pollution, changed default tool configuration or a real resume/fork setup regression and requires reproduction/classification.
  invariants: Preserve the test's exact resume/fork environment contract, production model/tool configuration, image-generation behavior in tests that own it, root/subagent lifecycle and rollout restoration semantics.
  prohibited_paths: No ignore/timeout increase/blanket expectation removal; no weakening assertions; no production change until root-cause evidence; no global test serialization unless shared mutable state is proven; no unrelated manager refactor.
  expected_shape: Reproduce with required stack, trace why this test registers/expects image generation, compare neighboring manager fixtures and isolate the smallest test-owned setup. Remove or localize unrelated expectation only if the target test cannot invoke it; otherwise fix the actual fixture or production regression and add coverage.
  regression_matrix: Exact failing test repeatedly; neighboring resume/fork and image-generation tests; default and larger-stack distinction; thread-service focused suite; debug app-server build if production/test-support code changes; `git diff --check`; fixed reviewer Pass.
  next_action: None. Test-only cleanup requires no Runtime Capsule build/restart.
  validation: Owner reproduced the unmodified-base failure with `RUST_MIN_STACK=16777216`: the test reached logic and failed at the resume `!image_gen_tool` assertion. History and current assignment tracing proved the assertion came from `03938241d` when `image_gen_tool` represented hosted Responses image generation; `d121457288` later moved it to standalone Images API eligibility and updated authoritative session tests to expect true for rustponsesapi. This manager test only builds turn contexts and cannot invoke image generation, so the two stale assertions did not cover rollout restoration. The minimal fix deletes only those assertions while retaining resume/fork cwd positive and negative assertions plus hosted web-search restoration coverage. Fixed reviewer returned Pass with no P0/P1/P2 or test gap. The exact target passed twice with `RUST_MIN_STACK=16777216`; default stack still aborts with the pre-existing stack overflow. `rollout_path_resume_and_fork_read_history_through_thread_store`, the authoritative rustponsesapi hosted/native capability test, and two model-service standalone image-generation tests passed. The single-threaded manager suite passed 37/39; the two unrelated failures are pre-existing agent-path collisions at `/codex_home` in `resume_stopped_thread_from_rollout_spawns_new_thread` and `shutdown_all_threads_bounded_submits_shutdown_to_every_thread`, with the former also failing alone. PM merged by Git, reran the fully qualified exact target with `RUST_MIN_STACK=16777216` and the neighboring rollout-path test on canonical; both passed. No production or test-support code changed, so no app-server build or Capsule delivery was required. `git diff --check` passed.
  commit: owner `5213b24ed`; owner progress `a468e609f`; canonical merge `670cd8943`

- id: code-health-43-thread-service-manager-home-isolation
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `fix/thread-service-manager-home-isolation`
  task_type: backend_test_infrastructure_bugfix
  depends_on: canonical `7d076cdbb`
  files: thread-service manager test fixtures and the narrow agent-path/home setup directly responsible for `/codex_home` collisions; production agent namespace and path-resolution contracts excluded unless diagnosis proves a production defect
  base_commit: `7d076cdbb`
  status: canonical_merged_complete
  design_intent: Make the two manager tests independent and deterministic by giving each test-owned runtime the correct isolated home/path facts at the owning fixture boundary, without globally serializing the suite or weakening global `/` agent-path semantics.
  current_problem_model: The single-threaded manager suite passed 37/39 during code-health-42 validation. `resume_stopped_thread_from_rollout_spawns_new_thread` and `shutdown_all_threads_bounded_submits_shutdown_to_every_thread` collide on `/codex_home`; the former also fails alone. This points to stale/global fixture identity or an incorrect default home/path derivation, but diagnosis must distinguish test leakage from a real ThreadService namespace defect.
  invariants: Agent paths remain a ThreadService-global virtual `/` namespace; absolute references remain cross-project/root-group capable; relative resolution, persisted cwd restore and current production root/subagent identity remain unchanged; the tests must still prove stopped-thread resume and bounded shutdown semantics.
  prohibited_paths: No global test serialization, ignore, retry, timeout increase, assertion weakening or hard-coded alternate path; no production namespace special-case for these test names; no broad home/config refactor; no permanent `RUST_MIN_STACK` workaround; no production change without isolated reproduction and call-chain evidence.
  expected_shape: Reproduce each failure alone and together, identify who creates `/codex_home`, trace fixture cleanup and persisted/global registration lifetime, then correct the narrowest fixture or production ownership boundary. Prefer unique test-owned temp home/path derivation and explicit cleanup when that matches production inputs. If the failure is a real production collision, stop after a design note unless the smallest fix preserves all namespace invariants.
  regression_matrix: Both failing tests alone and together; the manager suite single-threaded; adjacent root/resume/fork/agent-path tests; repeated execution to expose leakage; default versus larger-stack distinction recorded separately; debug app-server build only if production/test-support code changes; `git diff --check`; fixed reviewer Pass.
  next_action: None. Test-only fixture correction requires no Capsule build/restart.
  validation: On the unmodified base, both target tests reproduced independently with `RUST_MIN_STACK=16777216`: stopped resume failed when reserving `/codex_home` after the source thread had terminated, while bounded shutdown failed when starting its second live root. The failures had separate fixture causes. The stopped-resume test shut down the concrete thread but left its live entry and cwd-derived root path registered in `ThreadService`; it now explicitly removes that stopped source before resuming the same persisted thread id and rollout. The bounded-shutdown test attempted to model two simultaneous roots with the same cwd, which correctly collided in the global `/` namespace; its second root now uses a real second project directory under the test tempdir while sharing the same manager and home. No production namespace, path derivation or cleanup code changed. Fixed reviewer returned Pass with no P0/P1/P2, coverage gap or unrelated churn. Each target test passed twice with the larger stack and once with the default stack. The single-threaded manager suite passed 39/39 in one process. Four root-scope agent-path tests, `plain_resume_reclaims_its_persisted_path_but_fork_cannot_take_it`, and `resume_and_fork_do_not_restore_thread_environments_from_rollout` passed. The separate default-stack overflow in the heavier environment test remains unrelated; both target tests pass on the default stack. PM resolved only the adjacent progress-file merge conflict, retained the independent code-health-44 audit record, and merged the owner branch by Git. Both fully qualified target tests then passed on canonical with the default stack. No app-server build was required because only manager test fixtures changed. `git diff --check` passed.
  commit: owner `cad9b33f5`; owner progress `ac5a98b07`; canonical merge `02de24c1d`

- id: code-health-44-model-service-stale-retry-fake
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `cleanup/code-health-44-model-service-stale-retry-fake`
  task_type: backend_test_dead_surface_cleanup
  depends_on: canonical `201da481c`
  files: `codex-rs/model-service/tests/responses_websocket_stale_retry.rs` unused fake turn-state fields/methods only; production turn-session/SSE/WebSocket clients and other test helpers excluded
  base_commit: `201da481c`
  status: canonical_merged_complete
  design_intent: Remove the fake's unowned response turn-state scaffolding so the integration fixture exposes only observations that tests actually drive or assert, while production turn-state lifecycle remains solely owned by model-service client code.
  current_problem_model: The authoritative integration-target check reports five dead `FakeWebsocketState` fields and five unused methods for HTTP/WS response turn-state queues and observed vectors. Full-repo caller and history audit found definitions only: all ten arrived together in `e22db2f5f4`, never gained a caller, and are not feature- or target-gated. The same fixture's real reset/account-identity coverage uses `connect_turn_states`; production turn-state lifecycle is owned by `client/turn_session.rs`, `responses_sse.rs`, and `responses_websocket_client.rs`.
  invariants: Preserve every existing stale-retry request, logical request id, send context, auth header, connection turn-state and reset/account identity assertion; no production/API/schema behavior changes.
  prohibited_paths: No production edits; no replacement abstraction or future-facing fake state; no warning suppression; no deletion of active `connect_turn_states` or assertions; no bundling the separate thread-service wrapper or timeout-alias candidates; no test weakening or bulk formatting.
  expected_shape: Delete only the ten zero-caller fields/methods and directly orphaned initialization lines/imports if any. The resulting fake keeps the current request/connection observations as the single test-owned surface.
  regression_matrix: Full `responses_websocket_stale_retry` integration target; target-specific check with selected warnings absent; debug app-server build; exact residual symbol search; `git diff --check`; fixed reviewer Pass.
  next_action: None. Test-only deletion requires no Capsule or runtime restart.
  validation: Deleted exactly the five zero-caller fake fields and their two setters/three getters, 46 lines total, from the single integration-test file. The active request, logical request id, send context, auth header and `connect_turn_states` observations and assertions are unchanged. Exact residual search for all ten removed symbols returned zero matches. Fixed reviewer `/self/owner_dev/reviewer` approved with no blocking findings or coverage gaps. `cargo test --manifest-path codex-rs/Cargo.toml -p model-service --test responses_websocket_stale_retry` passed 16/16. The target-specific `cargo check` passed with the selected warnings absent. The debug app-server build passed with only the existing macOS compact-unwind linker warning and third-party future-incompat notice. PM resolved only the progress-file status conflict, merged the owner branch by Git and reran the full integration target on canonical; all 16 tests passed. `git diff --check` passed. Existing untracked renderer artifacts remained untouched.
  commit: owner `7963aafce`; owner progress `ddb9bd34b`; canonical merge `6e04d546f`

- id: code-health-45-thread-service-test-model-wrapper
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `cleanup/code-health-45-thread-service-test-model-wrapper`
  task_type: backend_test_dead_surface_cleanup
  depends_on: canonical `e76039acfdc3af37fe8a50156f3441d31b1a926d`
  files: `codex-rs/thread-service/src/session/tests/turn_flow.rs::build_test_model_service` and directly orphaned test-only imports only; active transport-state/config helpers and production client/session code excluded
  base_commit: `e76039acfdc3af37fe8a50156f3441d31b1a926d`
  status: canonical_merged_complete
  design_intent: Remove the obsolete default transport-registry wrapper so session tests use only the explicit fixture owners that expose the transport state or configuration they actually require.
  current_problem_model: The all-target thread-service check reports `build_test_model_service` as dead. Full-repo audit found zero callers. History shows `6d31f1d077` migrated all three callers to `build_test_model_service_with_transport_state` to share and observe the registry but left the old wrapper behind; guardian config tests separately use `build_test_model_service_for_config`.
  invariants: Preserve runtime-feature shared transport registry assertions, guardian config setup, model-service construction, websocket timeout behavior and production session/client behavior.
  prohibited_paths: No production edits; no change to active `build_test_model_service_with_transport_state` or `build_test_model_service_for_config`; no bundling the separate model-service timeout alias; no warning suppression, replacement abstraction, test weakening or bulk formatting.
  expected_shape: Delete only the zero-caller wrapper and any import proven orphaned by that deletion, approximately 14 lines. Existing callers and fixture ownership remain unchanged.
  regression_matrix: Thread-service lib-test/all-target compilation; runtime-features tests that own the explicit transport-state helper; guardian tests that own config-only setup; debug app-server build; exact residual symbol search; `git diff --check`; fixed reviewer Pass.
  next_action: None. Test-only deletion requires no Capsule or runtime restart.
  validation: Deleted only the zero-caller `build_test_model_service` wrapper, 15 lines total, from the single session test file; no import became orphaned. The active explicit transport-state helper, config-only helper, their ten callers, shared registry assertions, guardian setup and production paths are unchanged. Exact residual search returned zero matches. Fixed reviewer `/self/owner_dev/reviewer` approved with no blocking findings or coverage gaps. Thread-service lib-test compilation and all-target check passed, and the target dead-code warning disappeared; only the two known deprecated `TurnContext::cwd` warnings remained. Runtime-feature focused tests passed 4/4. The focused guardian tests `process_compacted_history_preserves_separate_guardian_developer_message` and `guardian_subagent_does_not_inherit_parent_exec_policy_rules` passed 1/1 each. Other exact guardian tests exposed existing fixture/runtime failures (`Arc::get_mut` single-ref assumption, dead `TurnContext`, disabled tool-service dispatch, and an expected validation-result mismatch); the removed zero-caller wrapper cannot affect those paths, so they remain out of scope. Debug app-server build and `git diff --check` passed. PM resolved only the progress-file status conflict, merged by Git and reran the full thread-service all-target check on canonical; it passed with the target warning absent. Existing untracked renderer artifacts remained untouched.
  commit: owner `32fb1dd94`; owner progress `58bad8bad`; canonical merge `aad1f0b15`

- id: code-health-71-exec-policy-windows-contract-tests
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `refactor/code-health-71-exec-policy-windows-contract-tests`
  task_type: backend_platform_test_ownership_recovery
  depends_on: code-health-69 audit and completed code-health-70 cross-platform residual
  files: the five historical Windows companion contracts and a Windows-gated permissions exec-policy test module using current helpers
  base_commit: `66ee4a160`
  status: owner_assigned
  design_intent: Restore direct permissions-boundary ownership for all five PowerShell contracts without duplicating shell-utils parser or dangerous-command classifier tables.
  current_problem_model: Parser/safelist/classifier partial evidence exists, but no current Windows permissions tests preserve the historical adapter/direct-decision DTOs and complete outcomes; macOS execution cannot prove these branches.
  invariants: PowerShell wrapper parsing and origin, inner rule matching, Allow bypass, UnlessTrusted safelist decision, dangerous-command approval and amendment semantics remain unchanged.
  prohibited_paths: No production/API/visibility change solely for tests, no copied parser/classifier tables, no environment-dependent `pwsh` early return, no weakening to compile-only evidence, no claim of completion without native Windows execution, and no unrelated formatting churn.
  expected_shape: Add a Windows-gated current-owner test module or tightly grouped tests reusing existing private adapter/direct helpers, restoring exactly W1-W5 with complete DTO/enum equality and no external PowerShell process dependency.
  regression_matrix: Selected W1-W5 5/5 on native Windows; full permissions-service Windows suite; shell-utils Windows suite including real parser tests; command-service `unified_exec`; permissions-service lib check; macOS non-Windows regression suite; target rustfmt or documented baseline-only blocker; `git diff --check`; fixed reviewer Pass.
  next_action: Owner synchronizes dev-3, creates the named branch, restores exactly W1-W5 and obtains fixed-reviewer Pass. PM must arrange native Windows validation before marking complete; the available remote-tests skill supports Linux only and is not sufficient.
  validation: Pending.
  commit: Pending.

- id: code-health-70-exec-policy-absolute-requested-prefix-test
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `refactor/code-health-70-exec-policy-absolute-requested-prefix-test`
  task_type: backend_test_ownership_recovery
  depends_on: code-health-69 exact 76+5 audit
  files: historical `requested_prefix_rule_can_approve_absolute_path_commands` and only the current permissions exec-policy adapter test module/local fixture
  base_commit: `3ffe51caa`
  status: canonical_merged_complete
  design_intent: Close the only cross-platform residual by protecting the composition of host executable mapping and a requested prefix through the full permissions adapter.
  current_problem_model: Bare requested-prefix tests and absolute-host tests exist separately, but none combines an absolute cargo executable, requested `cargo install`, UnlessTrusted, read-only sandbox and the exact requested amendment.
  invariants: Host executable basename mapping, requested-prefix validation, approval projection and amendment contents remain unchanged.
  prohibited_paths: No production/API/visibility change, no generalized matrix, no duplicate isolated host/request-prefix tests, no weak assertion, no Windows residual work, and no unrelated formatting churn.
  expected_shape: Reproduce the historical input through the current full adapter fixture or the smallest necessary local extension, preserving the absolute executable mapping and asserting the complete NeedsApproval result with requested-prefix amendment.
  regression_matrix: Exact filter 1/1; full permissions-service suite; command-service `unified_exec`; permissions-service lib check; target rustfmt; `git diff --check`; fixed reviewer Pass.
  next_action: Restore and natively validate the five separately scoped Windows-only residuals.
  validation: Restored the historical exact-name test through the existing full adapter fixture with no fixture changes: empty policy; platform-correct absolute host `cargo` path; `cargo install cargo-insta`; requested prefix `cargo install`; UnlessTrusted; legacy read-only projected to both permission and filesystem policies; UseDefault; complete `NeedsApproval` equality including `reason: None` and the requested-prefix amendment. Fixed reviewer `/self/owner_dev_3/reviewer` approved with no findings and independently confirmed host basename resolution plus requested-prefix revalidation are exercised. Exact filter passed 1/1; owner permissions-service passed 82/82; command-service `unified_exec` filter passed 25/25; permissions-service lib check passed; `git diff --check` passed. Target `cargo +nightly fmt -p permissions-service -- --check` remains blocked by pre-existing import ordering in this file plus untouched `exec_policy_loader.rs` and `lib.rs`; applying it would introduce prohibited unrelated churn, and formatting the base version of this exact file reports the same import-only diff. PM reviewed the exact full-adapter test, merged by Git and reran canonical permissions-service 82/82. No production/API/visibility, fixture, or Windows changes; no Runtime Capsule or restart is required.
  commit: Owner test `9d2b953de`; owner progress `647ef8e92`; canonical merge `66ee4a160`.

- id: code-health-69-exec-policy-historical-accounting-audit
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `refactor/code-health-69-exec-policy-historical-accounting-audit`
  task_type: backend_test_ownership_audit
  depends_on: code-health-49 through code-health-68
  files: historical `84780e92c0^:codex-rs/execpolicy-loader/src/tests.rs`, its Windows companion tests, current owner test modules and durable accounting documentation only unless a concrete uncovered residual is proven
  base_commit: `4fc0bec22`
  status: canonical_merged_complete
  design_intent: Prove item-by-item that the historical 76 main tests have a current owner or an evidenced current equivalent, and separately classify all five Windows-only tests without treating macOS non-execution as coverage.
  current_problem_model: Incremental tranches now claim closure of the main-file residual, but completion still requires a fresh exact-name accounting against canonical current state; Windows-only cases remain a distinct platform evidence question.
  invariants: Historical inputs and assertions are the accounting authority; migrated, equivalent and residual are distinct statuses; platform-gated tests are never counted as executed on macOS.
  prohibited_paths: No count-only summary, fuzzy name matching, inference from passing suite totals, production/API changes, bulk reintroduction of the old monolith, or silently classifying Windows cases as covered.
  expected_shape: Produce a durable exact 76+5 table with historical test name, current owner/equivalent evidence, status and platform execution evidence; reconcile counts mechanically; identify any true residual as a separately bounded follow-up rather than hiding it in the audit.
  regression_matrix: Exact historical extraction and duplicate/count checks; exact current symbol searches; canonical ownership references; reviewer independent spot-check across every ownership group and all Windows cases; `git diff --check`. Run focused tests only if the audit uncovers and implements a missing test, otherwise this is documentation-only.
  next_action: Close the one cross-platform residual, then separately restore and validate the five Windows-only permissions contracts.
  validation: Historical extraction mechanically confirmed 76/76 unique main tests and 5/5 unique Windows companion tests, with zero duplicates and zero cross-file overlap. Exact current-name search found 71/76 main names and 0/5 Windows names. Main ownership reconciles as config 8 + loader 14 + permissions/manager 54 = 76; final status reconciles as 71 migrated + 4 current-equivalent + 6 residual = 81. The only main residual is `requested_prefix_rule_can_approve_absolute_path_commands`; all five Windows cases remain residual because current parser/classifier evidence is partial and no native-Windows permissions adapter/direct-decision outcome was executed. Fixed reviewer `/self/owner_dev_3/reviewer` independently checked the extraction, counts, ownership groups, five absent-main classifications, all Windows cases, predecessor commit ancestry and follow-up briefs, and approved with no findings. Documentation-only: no Rust test, build, rustfmt or lint was run. `git diff --check` passed. PM reviewed the complete 81-row durable table and merged it by Git; no Runtime Capsule or restart is required.
  commit: Owner audit `8787a3f59`; owner progress `69bdb9ae1`; canonical merge `fd48940b4`.

- id: code-health-68-exec-policy-mixed-precedence-tests
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `refactor/code-health-68-exec-policy-mixed-precedence-tests`
  task_type: backend_test_ownership_recovery
  depends_on: code-health-65 exact-eleven partition and completed direct-decision/profile-helper subgroups
  files: the final two historical mixed rule/sandbox precedence tests and only the current permissions exec-policy adapter test module/local fixture
  base_commit: `c24a90870`
  status: canonical_merged_complete
  design_intent: Close the final exact-eleven residual by directly protecting precedence when both an exec-policy rule and sandbox escalation influence the final adapter decision.
  current_problem_model: One historical case must preserve rule-first rejection semantics when rule and sandbox both prompt, while the other must reject when granular rule approval is disabled; existing isolated rule or sandbox tests do not prove their combined precedence.
  invariants: Explicit rule decision precedence, sandbox escalation handling, granular rules gate, rejection reason and amendment projection remain unchanged.
  prohibited_paths: No production/API/visibility change, no broad matrix, no variant-only assertion, no weakening of the first historical assertion, no duplication of completed sandbox-only/direct/profile slices, and no unrelated formatting churn.
  expected_shape: Reuse the current full adapter fixture only for these two mixed-input cases; reproduce historical inputs, strengthen the historically weak first assertion to complete enum equality using the production contract, and document why each case is not equivalent to isolated coverage.
  regression_matrix: Both exact filters nonzero; full permissions-service suite; shell-utils full suite; command-service `unified_exec`; permissions-service lib check; target rustfmt; `git diff --check`; fixed reviewer Pass.
  next_action: Run the exact historical 76+5 accounting audit before declaring the migration family complete.
  validation: Confirmed isolated rule-only and sandbox-only tests do not cover an evaluation containing both an explicit rule Prompt and an unmatched restricted-sandbox escalation Prompt. Restored the two historical mixed inputs through the full adapter fixture. With granular rule and sandbox approvals enabled, the formerly weak assertion is strengthened to the complete NeedsApproval result: the exact original-wrapper policy reason and no proposed amendment because a policy Prompt matched. With granular `rules` disabled, rule-first prompt-source precedence returns the exact rules-approval Forbidden reason even though sandbox approval remains enabled. Fixed reviewer `/self/owner_dev_3/reviewer` passed with no findings. Each selected exact filter passed 1/1; owner permissions-service passed 81/81; shell-utils passed 138/138; command-service `unified_exec` passed 25/25; permissions-service lib check passed. Target file rustfmt ran and unrelated pre-existing import-order churn was restored; final `git diff --check` passed. PM reviewed the complete enum assertions, merged by Git and reran canonical permissions-service 81/81. This is test-only coverage and requires no Runtime Capsule or restart.
  commit: owner `8ac55134a`; owner progress `f466cbfee`; canonical merge `e8ba763ee`.

- id: code-health-67-exec-policy-managed-profile-helper-tests
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `refactor/code-health-67-exec-policy-managed-profile-helper-tests`
  task_type: backend_test_ownership_recovery
  depends_on: code-health-65 exact-eleven partition and code-health-66 direct-decision subgroup
  files: the two remaining historical `profile_is_managed_read_only` tests and only the current permissions exec-policy private test module
  base_commit: `1b496511d`
  status: canonical_merged_complete
  design_intent: Give the private managed-profile classification helper direct ownership of its two edge contracts without routing through unrelated approval decisions.
  current_problem_model: A managed profile with cwd write access must not be classified read-only, while a managed profile whose write root cannot be resolved must remain conservatively read-only; neither edge is explicitly owned by current direct tests.
  invariants: Managed write-root resolution and conservative failure behavior remain unchanged; cwd write access is distinguished from an effectively read-only profile.
  prohibited_paths: No production/API/visibility change, no adapter-level surrogate, no generalized profile matrix, no weak boolean smoke assertion without preserving the historical setup, and no bundling of mixed rule/sandbox precedence.
  expected_shape: Compare both historical fixtures and assertions against the current helper and constructors, then add exactly the two missing direct tests beside `profile_is_managed_read_only`.
  regression_matrix: Both exact filters nonzero; full permissions-service suite; affected command-service `unified_exec`; permissions-service lib check; target rustfmt; `git diff --check`; fixed reviewer Pass.
  next_action: Continue with the separately owned mixed rule/sandbox precedence residual.
  validation: Historical exact-two accounting found no current direct-helper equivalents. Restored the original filesystem fixtures directly against `profile_is_managed_read_only`: Root read plus ProjectRoots write resolves `/tmp/project` as a writable root and returns false; Root read plus an unknown future special-path write root cannot resolve, produces no writable root and conservatively returns true. Both construct the managed profile with `PermissionProfile::from_runtime_permissions` and restricted network policy. Fixed reviewer `/self/owner_dev_3/reviewer` passed with no findings. Each selected exact filter passed 1/1; owner permissions-service passed 79/79; command-service `unified_exec` passed 25/25; permissions-service lib check passed. Target file rustfmt ran and unrelated pre-existing import-order churn was restored; final `git diff --check` passed. PM reviewed the exact helper fixtures, merged by Git and reran canonical permissions-service 79/79. This is test-only coverage and requires no Runtime Capsule or restart.
  commit: owner `d9ed550bb`; owner progress `c8cd9677e`; canonical merge `da7259ea8`.

- id: code-health-66-exec-policy-direct-decision-tests
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `refactor/code-health-66-exec-policy-direct-decision-tests`
  task_type: backend_test_ownership_recovery
  depends_on: code-health-65 exact-eleven partition and sandbox-override subgroup
  files: the three remaining historical direct `render_decision_for_unmatched_command` tests and only the current permissions exec-policy test module/local fixtures
  base_commit: `2d7926a49`
  status: canonical_merged_complete
  design_intent: Restore the direct unmatched-decision contract at its current private helper boundary without duplicating full adapter coverage.
  current_problem_model: Three historical cases directly exercise how unmatched or known-safe commands combine OnRequest approval, restricted sandbox escalation and split permission-profile/filesystem policy; current integration coverage does not make this helper-level decision table explicit.
  invariants: OnRequest escalation prompts remain intact for unmatched and known-safe commands; permission profile and filesystem sandbox policy remain separate inputs; exact approval outcome, reason and amendment semantics remain unchanged.
  prohibited_paths: No production/API/visibility change, no full adapter fixture for these direct-helper cases, no broad matrix, no weak variant-only assertions, and no bundling of the managed-profile or mixed-precedence residuals.
  expected_shape: Compare all three historical inputs and assertions against current helper signature, then add exactly the missing direct-helper tests beside the private helper using complete enum equality and existing constructors.
  regression_matrix: Selected direct-helper tests nonzero; full permissions-service suite; affected command-service `unified_exec`; permissions-service lib check; target rustfmt; `git diff --check`; fixed reviewer Pass.
  next_action: Continue with the separately owned managed-profile helper residual.
  validation: Historical exact-three accounting found no current direct-helper equivalents. Restored each case directly against `render_decision_for_unmatched_command`: unmatched Granular with all approvals enabled plus managed read-only/restricted escalation returns Prompt; unmatched OnRequest with a Disabled permission profile but explicitly Restricted filesystem policy returns Prompt, preserving split input semantics; and known-safe `echo hello` under OnRequest workspace-write restricted escalation returns Prompt. No full adapter fixture was used. Fixed reviewer `/self/owner_dev_3/reviewer` passed with no findings. Each selected exact filter passed 1/1; owner permissions-service passed 77/77; command-service `unified_exec` passed 25/25; permissions-service lib check passed. Target file rustfmt ran and unrelated pre-existing import-order churn was restored; final `git diff --check` passed. PM reviewed the exact helper-boundary diff, merged by Git and reran canonical permissions-service 77/77. This is test-only coverage and requires no Runtime Capsule or restart.
  commit: owner `fbedba1da`; owner progress `9fc1bea60`; canonical merge `9f494afc9`.

- id: code-health-65-exec-policy-granular-profile-tests
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `refactor/code-health-65-exec-policy-granular-profile-tests`
  task_type: backend_test_ownership_recovery
  depends_on: code-health-54 exact partition and completed slices 55-64
  files: the final eleven historical granular/profile decision tests, partitioned by current owner, and only one selected coherent owner subgroup
  base_commit: `c690a9fe7`
  status: canonical_merged_complete
  design_intent: Resolve the final unclassified historical exec-policy group by separating permission-profile, sandbox-permission and granular decision semantics into current-owner slices.
  current_problem_model: All other 43 runtime/manager tests from the exact 54-test partition have been migrated or proven equivalent; eleven granular/profile tests remain, but may span multiple semantic owners and current equivalents.
  invariants: Permission profile, sandbox permission, approval policy, policy decision precedence, bypass and amendment semantics remain unchanged.
  prohibited_paths: No forced eleven-test bundle, production/API/visibility change, broad combinatorial harness, weak assertions or duplication of completed slices.
  expected_shape: Produce an exact eleven-test table against all current coverage, rank natural subgroups, and implement at most one coherent subgroup in this tranche; leave any distinct residual subgroup named.
  regression_matrix: Exact eleven-test accounting; selected nonzero; full permissions-service suite; affected shell/command consumers; permissions lib check; fixed reviewer Pass; rustfmt and `git diff --check`.
  next_action: Continue as three separate follow-ups: direct-decision three, managed-profile helper two, then mixed rule/sandbox precedence two.
  validation: Exact-eleven accounting produced four owner subgroups: three direct `render_decision_for_unmatched_command` cases, two `profile_is_managed_read_only` cases, four sandbox-override adapter cases, and two mixed rule/sandbox precedence cases. This tranche selected only the four adapter cases because they share the existing synchronous fixture and the single sandbox override/granular `sandbox_approval` gate hotspot. Restored inline additional permissions and known-safe escalation as complete NeedsApproval/amendment outcomes, plus known-safe and unmatched escalation with granular sandbox approval disabled as complete Forbidden outcomes with the exact sandbox rejection reason. Fixed reviewer `/self/owner_dev_3/reviewer` passed with no findings. Selected filters passed 2/2 plus 2/2; owner permissions-service passed 74/74; shell-utils passed 138/138; command-service `unified_exec` passed 25/25; permissions-service lib check passed. Target file rustfmt ran and unrelated pre-existing import-order churn was restored; final `git diff --check` passed. PM reviewed the exact diff, merged by Git, and reran canonical permissions-service 74/74. This is test-only coverage and requires no Runtime Capsule or restart.
  commit: owner `d1635dcc1`; owner progress `fab36c851`; canonical merge `06c761be46`.

- id: code-health-64-exec-policy-requested-prefix-integration-tests
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `refactor/code-health-64-exec-policy-requested-prefix-integration-tests`
  task_type: backend_test_ownership_recovery
  depends_on: code-health-54 exact partition plus direct-helper and amendment slices
  files: the six historical heuristics/requested-prefix integration tests and only the current permissions adapter test module/local fixtures
  base_commit: `4a27619de`
  status: canonical_merged_complete
  design_intent: Close the requested-prefix integration boundary by distinguishing direct-helper validation from full adapter heuristic, policy and approval outcomes.
  current_problem_model: Six historical tests remain in this subgroup, while direct helper and automatic-amendment coverage now exist. Exact overlap and missing adapter residuals must be proven.
  invariants: Requested-prefix validation, heuristic fallback, explicit policy precedence, approval decision and amendment projection remain unchanged.
  prohibited_paths: No production/API/visibility change, duplicate direct-helper tests, broad harness, weak assertions or bundling the final granular/profile group.
  expected_shape: Produce an exact six-test equivalence table, skip helper/integration duplicates, and restore only missing full adapter outcomes using the existing fixture.
  regression_matrix: Exact six-test accounting; selected nonzero; full permissions-service suite; affected shell/command consumers; permissions lib check; fixed reviewer Pass; rustfmt and `git diff --check`.
  next_action: None for this slice; test-only change requires no app-server build, Capsule or runtime restart.
  validation: Exact-six accounting skipped two adapter-equivalent tests: the `cargo build` heuristics case is exactly covered by the automatic single-command amendment test, and the explicit-Allow plus unmatched-command heuristics case is covered by the automatic first-no-match integration test. Restored the four missing full adapter residuals: empty and whitespace `bash -lc` wrappers both produce NeedsApproval with the original wrapper argv amendment; a requested `cargo install` prefix is preserved through OnRequest read-only escalation; and a requested prefix that does not cover every parsed command falls back to the unmatched `rm -rf /tmp/codex` amendment. These do not duplicate the direct helper because they exercise parsing, escalation and final approval projection. Fixed reviewer `/self/owner_dev_3/reviewer` passed with no findings. Selected filters passed 2/2 plus 2/2; permissions-service passed 70/70; shell-utils passed 138/138; command-service `unified_exec` passed 25/25; permissions-service lib check passed. Target file rustfmt ran and unrelated pre-existing import-order churn was restored; final `git diff --check` passed. PM merged by Git as canonical `e1a96b398` and reran the complete canonical permissions-service suite successfully at 70/70.
  commit: owner `4035fbd2b`; owner progress `098f20310`; canonical merge `e1a96b398`.

- id: code-health-63-exec-policy-justification-rendering-test
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `refactor/code-health-63-exec-policy-justification-rendering-test`
  task_type: backend_test_ownership_recovery
  depends_on: code-health-62 exact partition
  files: the single historical forbidden-justification rendering test and only the current permissions adapter test module/local fixture
  base_commit: `eae0eea5b`
  status: canonical_merged_complete
  design_intent: Restore the explicit Forbidden policy justification rendering contract as its own narrow permissions presentation slice.
  current_problem_model: code-health-62 proved `justification_is_included_in_forbidden_exec_approval_requirement` is the sole missing member of its six-test group; no current equivalent protects the exact user-visible reason.
  invariants: Forbidden policy decision, matched-prefix rendering, justification text and wrapper command formatting remain unchanged.
  prohibited_paths: No production copy change, API/visibility change, broad harness, weak contains-only assertion or bundling other backlog slices.
  expected_shape: Mechanically adapt the one historical test into the existing permissions adapter test module and assert the complete `ExecApprovalRequirement::Forbidden` reason.
  regression_matrix: Exact test nonzero; full permissions-service suite; affected command-service consumer; permissions lib check; fixed reviewer Pass; rustfmt and `git diff --check`.
  next_action: None; test-only change requires no app-server build, Capsule or runtime restart.
  validation: Confirmed no current permissions adapter equivalent, then mechanically restored the historical explicit `rm` Forbidden policy input through `exec_approval_requirement_for_test`. The complete enum equality protects the exact user-visible reason ``rm -rf /some/important/folder` rejected: destructive command`, including wrapper command rendering and justification priority over the default forbidden-policy wording. Fixed reviewer `/self/owner_dev_3/reviewer` passed with no findings. Selected exact test passed 1/1; permissions-service passed 66/66; command-service `unified_exec` passed 25/25; permissions-service lib check passed. Target file rustfmt ran and unrelated pre-existing import-order churn was restored; final `git diff --check` passed. PM merged by Git as canonical `974b78e3d` and reran the complete canonical permissions-service suite successfully at 66/66.
  commit: owner `07f8ba1ee`; owner progress `8cc3e0e17`; canonical merge `974b78e3d`.

- id: code-health-62-exec-policy-precedence-tests
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `refactor/code-health-62-exec-policy-precedence-tests`
  task_type: backend_test_ownership_recovery
  depends_on: code-health-54 exact partition
  files: the six historical precedence/host/approval tests, split further by current owner if needed, and only proven owning test modules/fixtures
  base_commit: `0cf969898`
  status: canonical_merged_complete
  design_intent: Recover policy-precedence and host-executable approval boundaries at their current owners without conflating distinct semantic hotspots.
  current_problem_model: code-health-54 grouped six historical tests around precedence, host executables and approval, but exact current symbols, ownership subgroups and equivalent coverage remain unverified.
  invariants: Explicit policy decisions, host-executable trust, fallback heuristics, approval policy and sandbox outcomes preserve their current precedence ordering.
  prohibited_paths: No production/API/visibility change, no forced six-test bundle across owners, no broad harness, assertion weakening, or bundling granular/profile/requested-prefix slices.
  expected_shape: Produce an exact six-test owner/equivalence table; if multiple hotspots exist, implement only one coherent subgroup and leave the rest as named follow-ups.
  regression_matrix: Exact six-test accounting and selected nonzero tests; full permissions-service suite; affected shell/command consumers; permissions lib check; fixed reviewer Pass; rustfmt and `git diff --check`.
  next_action: Schedule the missing `justification_is_included_in_forbidden_exec_approval_requirement` explicit-policy rendering follow-up separately. This test-only slice requires no app-server build, Capsule or runtime restart.
  validation: Exact-six partition found three hotspots. Host trust was the only coherent missing subgroup selected here: restored allowed absolute executable resolution to `git` with Skip/bypass and disallowed same-basename path fallback with original absolute amendment. Explicit Prompt precedence already has exact integration coverage in `proposed_execpolicy_amendment_is_omitted_when_policy_prompts`; Prompt + Never conflict is covered by `dangerous_command_forbidden_in_external_sandbox_when_policy_matches`; cargo heuristics is exactly covered by `proposed_execpolicy_amendment_is_present_for_single_command_without_policy_match`. Forbidden justification rendering remains a named follow-up rather than being bundled with host resolution. The existing loader test only owns host metadata preservation and is not an adapter equivalent. Fixed reviewer `/self/owner_dev_3/reviewer` passed with no findings. Selected host filter passed 2/2; permissions-service passed 65/65; shell-utils passed 138/138; command-service `unified_exec` passed 25/25; permissions-service lib check passed. Target file rustfmt ran and unrelated pre-existing import-order churn was restored; final `git diff --check` passed. PM merged by Git as canonical `68e114ac2` and reran the complete canonical permissions-service suite successfully at 65/65.
  commit: owner `8104e0544`; owner progress `4cec7c9ea`; canonical merge `68e114ac2`.

- id: code-health-61-exec-policy-proposed-amendment-tests
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `refactor/code-health-61-exec-policy-proposed-amendment-tests`
  task_type: backend_test_ownership_recovery
  depends_on: code-health-54 exact partition and code-health-60 adapter fixture
  files: the six historical proposed-amendment integration tests and only the current permissions adapter test module/local fixtures
  base_commit: `30b2bbc7c`
  status: canonical_merged_complete
  design_intent: Restore the coherent integration contract governing when permissions proposes, preserves or suppresses exec-policy amendments across approval outcomes.
  current_problem_model: code-health-54 isolated six proposed-amendment integration tests; direct helper coverage now exists, but end-to-end adapter outcomes and equivalent current tests must be mapped before migration.
  invariants: Amendment generation requires the current safe/representable prefix and approval context; policy matches, complex parsing and forbidden outcomes suppress or preserve amendments exactly as current runtime semantics define.
  prohibited_paths: No production/API/visibility change, duplication of direct-helper or heredoc tests, broad harness, assertion weakening or bundling granular/profile/host slices.
  expected_shape: Map all six historical tests to current direct-helper and integration coverage, skip true duplicates, and restore only missing end-to-end adapter outcomes by reusing the existing synchronous fixture.
  regression_matrix: Exact six-test decision table; selected tests nonzero; full permissions-service suite; shell-utils and command-service consumers as affected; permissions lib check; fixed reviewer Pass; rustfmt and `git diff --check`.
  next_action: None for this slice; test-only change requires no app-server build, Capsule or runtime restart.
  validation: Exact-six accounting restored only the missing automatic-amendment adapter outcomes: single `cargo build` no-match produces a NeedsApproval amendment; explicit `rm` Prompt produces the exact policy reason and suppresses amendment; parsed `cargo build && echo ok` proposes the first prompting command; explicit `cat` Allow followed by unmatched `apple` proposes the first no-match; heuristic-safe `echo` returns Skip without bypass and preserves its amendment; explicit `python3` Allow returns Skip with bypass and suppresses amendment. Existing direct-helper tests own requested-prefix validation, heredoc tests own complex-parse suppression and multi-segment tests own all-segment bypass, so none is an integration equivalent. Fixed reviewer `/self/owner_dev_3/reviewer` passed with no findings. Selected filter passed 6/6; permissions-service passed 63/63; shell-utils passed 138/138; command-service `unified_exec` passed 25/25; permissions-service lib check passed. Target file rustfmt ran and unrelated pre-existing import-order churn was restored; final `git diff --check` passed. PM merged by Git as canonical `61ed96bfb` and reran the complete canonical permissions-service suite successfully at 63/63.
  commit: owner `833e121f5`; owner progress `5d3d4c8b2`; canonical merge `61ed96bfb`.

- id: code-health-60-exec-policy-dangerous-fallback-tests
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `refactor/code-health-60-exec-policy-dangerous-fallback-tests`
  task_type: backend_test_ownership_recovery
  depends_on: code-health-54 exact partition and code-health-56 shell-utils suite
  files: the four historical dangerous-command fallback tests and only their proven current owner test modules/fixtures
  base_commit: `7dd5fcf5c`
  status: canonical_merged_complete
  design_intent: Separate shell-utils dangerous-command classification from permissions fallback approval behavior, restoring only missing adapter decision coverage.
  current_problem_model: code-health-54 isolated four dangerous-fallback tests, while shell-utils now has extensive dangerous-command tests. Their permissions-specific fallback, approval and amendment residuals must be identified before migration.
  invariants: Dangerous command classification, fallback decision, sandbox bypass and approval/amendment semantics remain unchanged; detection tables are not duplicated across crates.
  prohibited_paths: No production classifier/refactor, visibility change, copying danger tables into permissions, broad harness, assertion weakening or bundling other exec-policy slices.
  expected_shape: Map all four historical tests to shell-utils classification equivalents and permissions residuals; skip pure classifier duplicates and migrate only missing adapter outcomes to the true owner.
  regression_matrix: Exact four-test decision table; selected tests nonzero; shell-utils 138/138; full permissions-service suite; affected command-service consumers; owning lib checks; fixed reviewer Pass; rustfmt and `git diff --check`.
  next_action: None for this slice; test-only change requires no app-server build, Capsule or runtime restart.
  validation: Mapped all four historical tests: shell-utils retains `rm -rf` and PowerShell dangerous-command classification ownership, while permissions-service now owns the missing DangerFullAccess + OnRequest approval/amendment, managed read-only + OnRequest/Never fallback, External + Never allow/amendment, and explicit Prompt policy + Never rejection outcomes. The PowerShell assertion is Windows-gated without an installed-`pwsh` early return; the same exact test always executes its managed read-only `rm` residual on every platform. Fixed reviewer `/self/owner_dev_3/reviewer` passed with no findings. Each selected exact-name filter ran 1/1; permissions-service passed 57/57, shell-utils passed 138/138, command-service `unified_exec` passed 25/25, and permissions-service plus shell-utils lib checks passed. Target file rustfmt ran; unrelated pre-existing package import-order drift was not retained. Final `git diff --check` passed. PM merged by Git as canonical `2bda9da44` and reran the complete canonical permissions-service suite successfully at 57/57.
  commit: owner `71d8e95bf`; owner progress `c119d3150`; canonical merge `2bda9da44`.

- id: code-health-59-exec-policy-multisegment-tests
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `refactor/code-health-59-exec-policy-multisegment-tests`
  task_type: backend_test_ownership_recovery
  depends_on: code-health-54 exact partition
  files: the two historical multi-segment bypass tests and only the current permissions adapter test module/local fixtures
  base_commit: `80f44fc49`
  status: canonical_merged_complete
  design_intent: Restore the multi-command aggregation boundary that decides whether exec-policy approval can bypass the sandbox when command segments have mixed policy outcomes.
  current_problem_model: code-health-54 isolated two historical multi-segment bypass tests; current equivalent coverage, command parsing path and aggregation semantics have not yet been confirmed.
  invariants: All parsed command segments participate in policy evaluation; sandbox bypass occurs only under the current complete-segment contract, and approval/amendment semantics remain unchanged.
  prohibited_paths: No production/API/visibility change, shell parser duplication, heredoc or other integration slice, broad harness, assertion weakening or test-only special casing.
  expected_shape: Map both historical tests to current adapter symbols and existing coverage, then restore only the missing mixed-segment aggregation assertions in the existing permissions test owner.
  regression_matrix: Exact two-test mapping/nonzero execution; full permissions-service suite; shell-utils full suite if parsing is involved; command-service unified-exec consumers; permissions lib check; fixed reviewer Pass; rustfmt and `git diff --check`.
  next_action: None for this slice; test-only change requires no app-server build, Capsule or runtime restart.
  validation: Exact mapping found no permissions-layer equivalents for either historical test. Both exercise `commands_for_exec_policy` segment lowering, aggregate policy evaluation and the adapter's separate `commands.iter().all(...)` explicit-Allow gate; shell-utils covers segmentation only. `multi_segment_shell_requires_policy_allow_for_every_segment_to_bypass_sandbox` retains the exact three-segment cat/curl/bash command, cat-only Allow policy and OnRequest/Never loop. Both fallbacks allow the unmatched segments and produce an aggregate Skip, while the complete-segment contract must keep `bypass_sandbox: false` and amendment None. `multi_segment_shell_bypasses_sandbox_when_every_segment_matches_policy_allow` retains explicit Allow rules for all three segments and requires `bypass_sandbox: true`. Restored both beside the adapter by reusing the existing synchronous in-memory fixture; the fixture was mechanically renamed from heredoc-specific to generic and its original seven calls and implementation are unchanged. No parser assertions were copied and no production, API, visibility, dependency or lockfile change was made. The fixed reviewer passed the semantic and final one-file reviews with no findings. Selected tests passed 2/2; permissions-service passed 53/53; locked shell-utils passed 138/138; command-service unified-exec consumers passed 25/25; permissions-service lib check passed. Package rustfmt completed, unrelated existing cross-file/import ordering churn was restored, and final `git diff --check` passed. PM merged by Git as canonical `b5c93e282` and reran the complete canonical permissions-service suite successfully at 53/53.
  commit: owner `d2c0f4721`; owner progress `77903e332`; canonical merge `b5c93e282`.

- id: code-health-58-exec-policy-manager-persistence-tests
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `refactor/code-health-58-exec-policy-manager-persistence-tests`
  task_type: backend_test_ownership_recovery
  depends_on: code-health-54 exact partition
  files: the two historical manager-persistence tests and only the current `exec_policy_manager` owner test module/local fixtures
  base_commit: `4570bc990`
  status: canonical_merged_complete
  design_intent: Restore the smallest manager-owned exec-policy persistence/update contract beside the current manager implementation without reviving the historical loader harness.
  current_problem_model: code-health-54 isolated two historical manager-persistence tests with no current exact-name coverage; their current API drift, equivalent coverage and fixture requirements must be confirmed.
  invariants: Manager current-policy state, amendment persistence, file ownership and reload/update ordering remain unchanged; filesystem effects are isolated to temporary directories.
  prohibited_paths: No production/API/visibility change, broad manager harness, loader/config tests, shared persistent state, assertion weakening or bundling other exec-policy slices.
  expected_shape: Map both historical tests to current manager APIs and existing coverage, then mechanically restore missing semantics in the manager's own test module using minimal temp fixtures.
  regression_matrix: Exact two-test mapping and nonzero execution; full permissions-service suite; loader/network/adapter guardians; affected command-service consumers; permissions lib check; fixed reviewer Pass; rustfmt and `git diff --check`.
  next_action: None for this slice; test-only change requires no app-server build, Capsule or runtime restart.
  validation: Exact two-test mapping found no current manager-level equivalents. `append_execpolicy_amendment_updates_policy_and_file` still targets `append_amendment_and_update`, `current` and `default_policy_path`; lower permissions-service-api tests cover blocking file append only, while this test uniquely protects that manager return implies both disk persistence and in-memory policy update. `append_execpolicy_amendment_rejects_empty_prefix` uniquely protects manager wrapping of lower `AmendError::EmptyPrefix` as `ExecPolicyUpdateError::AppendRule`. Both were restored directly in a private-access `exec_policy_manager.rs` test module with independent tempdirs and no loader harness. The fixed reviewer found that the historical success assertion used an Allow fallback and therefore could pass without an in-memory update; the test was strengthened to use a Forbidden fallback and assert the complete unique Allow `PrefixRuleMatch`, while retaining the exact serialized file assertion. Reviewer passed the corrected assertion and final one-file diff with no remaining findings. Selected tests passed 2/2; permissions-service passed 51/51; loader guardian passed 14/14; network guardian passed 16/16; adapter guardian passed 17/17; command-service unified-exec consumers passed 25/25; permissions-service lib check passed. Package rustfmt completed, all unrelated existing cross-file/import ordering churn was restored, and final `git diff --check` passed. Only the manager owner file changed; no production, API, visibility, dependency or lockfile change was made. PM merged by Git as canonical `bada5d8df` and reran the complete canonical permissions-service suite successfully at 51/51.
  commit: owner `3ee386b70`; owner progress `ca2e6fab9`; canonical merge `bada5d8df`.

- id: code-health-57-exec-policy-heredoc-tests
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `refactor/code-health-57-exec-policy-heredoc-tests`
  task_type: backend_test_ownership_recovery
  depends_on: code-health-54 partition and code-health-56 shell-utils test restoration
  files: the seven historical heredoc tests from the remaining exec-policy backlog and only their proven current owner test modules/fixtures
  base_commit: `cd8af83ca`
  status: canonical_merged_complete
  design_intent: Separate lower-level heredoc parsing coverage from permissions-specific command DTO/evaluation behavior, restoring only non-duplicated current-owner tests.
  current_problem_model: code-health-54 partitioned seven historical heredoc tests, while shell-utils now has a healthy 138-test suite containing substantial heredoc parser coverage. The historical assertions must be mapped against those current tests before any permissions migration.
  invariants: Heredoc parsing safety, command segmentation, exec-policy DTO origin/complexity and evaluation behavior remain unchanged; lower-level parser coverage is not duplicated in permissions.
  prohibited_paths: No production/parser refactor, visibility change, broad async harness, migration of all seven by default, assertion weakening, or bundling other exec-policy slices.
  expected_shape: Map all seven historical tests to shell-utils equivalents and permissions-specific residual semantics; skip equivalent parser cases and migrate only missing adapter/evaluation coverage to the true owner.
  regression_matrix: Exact seven-test decision table; selected tests nonzero; shell-utils 138/138; permissions 42/42 plus selected; affected command-service consumers; owning lib checks; fixed reviewer Pass; rustfmt and `git diff --check`.
  next_action: None for this slice; test-only change requires no app-server build, Capsule or runtime restart.
  validation: Exact seven-test accounting separated the shell-utils parser owner from permissions residual ownership. `evaluates_heredoc_script_against_prefix_rules` maps to the lower parser's positive heredoc-prefix case but uniquely protects allow-rule evaluation and sandbox bypass. `omits_auto_amendment_for_heredoc_fallback_prompts` protects the permissions complex-parsing auto-amendment gate. The two `drops_requested_amendment...` tests separately protect suppression when the requested prefix does and does not match. `heredoc_with_variable_assignment_is_not_reduced_to_allowed_prefix` maps to shell-utils' variable-assignment rejection but uniquely protects original-wrapper fallback, no `cat` allow bypass and wrapper amendment. The two heredoc redirect tests map to shell-utils' extra-file-redirect rejection but separately protect workspace UseDefault in-sandbox behavior and RequireEscalated prompting, both with original-wrapper amendments. Therefore parser-equivalent assertions were not copied, while all seven missing permissions residuals were restored in the existing `exec_policy.rs` test module using one synchronous in-memory fixture and the current authoritative legacy sandbox conversions. No production, API, visibility, dependency or lockfile change was made. The first selected compile found only a stale private import path for `SandboxPolicy`; it was mechanically adapted to the public `protocol::protocol` owner and the fixed reviewer reapproved it. The reviewer passed the initial semantic review, import adaptation and final one-file diff with no findings. Selected tests passed 7/7; permissions-service passed 49/49 (the existing 42 plus seven); locked shell-utils passed 138/138; command-service unified-exec consumers passed 25/25; permissions-service and shell-utils lib checks passed. Package rustfmt completed, all unrelated pre-existing cross-file/import ordering churn was restored, final `git diff --check` passed, and the code commit contains only the owning test file. PM merged by Git as canonical `a8fbf734a` and reran the complete canonical permissions-service suite successfully at 49/49.
  commit: owner `0e0d82863`; owner progress `123715eef`; canonical merge `a8fbf734a`.

- id: code-health-56-shell-utils-test-dependency
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `fix/code-health-56-shell-utils-test-dependency`
  task_type: backend_test_dependency_boundary
  depends_on: blocker discovered during code-health-55
  files: shell-utils test-only dependency declaration and directly affected parse-command tests; production shell-utils dependencies/logic excluded
  base_commit: `52cb063c1`
  status: canonical_merged_complete
  design_intent: Restore the shell-utils owning test target by declaring its directly used test-only error type dependency at the correct Cargo boundary.
  current_problem_model: `cargo test -p codex-shell-utils` fails at `shell-utils/src/parse_command.rs:165` because a test returns `anyhow::Result` while shell-utils does not declare `anyhow` as a dev-dependency; its production lib check passes.
  invariants: Production shell parsing behavior, APIs and normal dependency feature graph remain unchanged; existing tests execute rather than being rewritten around the missing dependency.
  prohibited_paths: No production dependency addition, test signature/body rewrite merely to avoid the direct dependency, warning suppression, parser refactor or unrelated Cargo cleanup.
  expected_shape: Reproduce the exact E0433, prove `anyhow` is test-only and already a workspace dependency, add the minimal dev-dependency edge, and update lock metadata only if Cargo requires it.
  regression_matrix: shell-utils all-target no-run and full suite; affected parse-command test nonzero; shell-utils lib check; production/test dependency graph comparison; permissions 42/42 downstream guardian; fixed reviewer Pass; `git diff --check`.
  next_action: None; test-only dependency repair requires no app-server build, Capsule or runtime restart.
  validation: Exact reproduction with locked state failed at `shell-utils/src/parse_command.rs:165` with E0433 because `supports_searching_for_navigate_to_route() -> anyhow::Result<()>` directly used `anyhow` inside the file's `#[cfg(test)]` module while shell-utils declared no direct dependency. Whole-crate search found no production use and no other shell-utils use. Added only `anyhow = { workspace = true }` under shell-utils `[dev-dependencies]`; the workspace already owns `anyhow = "1"`. The fixed reviewer correctly found that the first manifest-only diff left the shell-utils package stanza stale, so Cargo regenerated the minimal lock metadata: one matching `"anyhow"` edge and no package/version/checksum changes. Reviewer then passed the corrected two-line final diff with no remaining findings. Locked all-target no-run passed; full shell-utils passed 138/138; the affected parse-command test passed 1/1; shell-utils lib check passed; permissions downstream guardian passed 42/42. Cargo tree shows no direct normal/build `anyhow` edge from shell-utils; the normal graph's existing transitive copy remains under `protocol -> codex-network-proxy-api`, while the dev graph now explicitly contains direct `anyhow v1.0.101` and `pretty_assertions`. No Rust files changed, so rustfmt was not applicable; `git diff --check` passed. PM merged by Git as canonical `19dcdc75e` and reran the locked canonical shell-utils full suite successfully at 138/138.
  commit: owner `f6345a073`; owner progress `9fd904b87`; canonical merge `19dcdc75e`.

- id: code-health-55-exec-policy-shell-parsing-tests
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `refactor/code-health-55-exec-policy-shell-parsing-tests`
  task_type: backend_test_ownership_recovery
  depends_on: code-health-54 exact partition at canonical `7259e02cf`
  files: the three historical shell-parsing tests from the remaining exec-policy backlog and only their current owning test module/fixtures
  base_commit: `a7ec3a897`
  status: canonical_merged_complete
  design_intent: Resolve the smallest remaining exec-policy slice by proving whether its shell-parsing behavior belongs in permissions exec-policy, an existing shell parser owner, or is already equivalently covered, then recover only genuinely missing coverage.
  current_problem_model: code-health-54 partitioned three historical tests as shell parsing, but their exact names, current production call path and equivalent coverage have not yet been revalidated against current shell utilities.
  invariants: Shell tokenization/quoting and exec-policy evaluation semantics remain unchanged; tests live with the current behavior owner and do not duplicate lower-level parser coverage.
  prohibited_paths: No shell parser or production refactor, visibility change, broad harness, heredoc/integration tests, assertion weakening or migration merely because the tests historically lived in execpolicy-loader.
  expected_shape: Map the exact three names to current symbols and existing coverage; migrate them mechanically only if they protect exec-policy-specific interpretation. Otherwise record a complete no-migration proof or move coverage to the true lower-level owner.
  regression_matrix: Exact three-test mapping; selected tests nonzero if migrated; full owning crate suite; permissions 39/39 guardian; affected shell/command downstream tests; owning lib check; fixed reviewer Pass; rustfmt and `git diff --check`.
  next_action: None for this slice; track the independent shell-utils missing `anyhow` dev-dependency as a follow-up. Test-only change requires no app-server build, Capsule or runtime restart.
  validation: Exact mapping proved all three historical tests belong to the permissions adapter rather than the lower-level parser. `evaluates_bash_lc_inner_commands` protects the exec-policy-specific handoff from a parsed `bash -lc` inner command to policy evaluation while preserving the original wrapper in the exact forbidden reason. The empty and whitespace tests protect `commands_for_exec_policy`'s non-empty guard and fallback DTO contract: original argv, `used_complex_parsing: false`, and `ExecPolicyCommandOrigin::Generic`. Shell-utils owns tokenization, quoting and segmentation but has no equivalent coverage for either permissions DTO/fallback behavior or the policy evaluation/rendering integration; exact-name and semantic searches found no current equivalents. Restored only these three tests in the existing `exec_policy.rs` test module with no production, API, visibility, dependency or lockfile change. The fixed reviewer passed both the semantic review and final one-file diff review with no findings. Selected tests passed at 1/1 plus 2/2; full permissions-service passed 42/42; the pre-existing permissions guardian passed 39/39 with the three selected tests skipped; command-service unified-exec downstream passed 25/25; permissions-service and shell-utils lib checks passed; package rustfmt completed, all unrelated pre-existing cross-file/import ordering changes were restored, and final `git diff --check` passed. PM merged by Git as canonical `5e8604364` and reran the complete canonical permissions-service suite successfully at 42/42. The shell-utils full test target remains independently blocked because `shell-utils/src/parse_command.rs:165` uses `anyhow::Result` without an `anyhow` dev-dependency; this tranche does not modify shell-utils or Cargo metadata, and its production lib check passed.
  commit: owner `bd33bd5cf`; owner progress `2d30055b4`; canonical merge `5e8604364`.

- id: code-health-54-permissions-exec-policy-runtime-tests
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `refactor/code-health-54-permissions-exec-policy-runtime-tests`
  task_type: backend_test_ownership_recovery
  depends_on: code-health-52 ownership partition at canonical `a9bc8a7b9`
  files: one bounded current-owner slice selected from the 54 historical permissions runtime/manager exec-policy tests, plus only its owning test module and necessary dev-only fixtures
  base_commit: `3b05627ec`
  status: canonical_merged_complete
  design_intent: Partition the remaining historical permissions runtime/manager coverage by current production subject, then recover one high-value coherent slice without recreating a large cross-owner suite.
  current_problem_model: The exact historical partition leaves 54 main-file tests outside loader/config ownership. Their current subjects span `permissions-service/src/exec_policy.rs`, `exec_policy_manager.rs` and potentially distinct evaluator/network/host-executable behaviors; current equivalent coverage and natural tranche boundaries are not yet proven.
  invariants: Exec-policy evaluation, precedence, network rules, host executable resolution and manager update semantics remain unchanged; existing equivalent tests are not duplicated.
  prohibited_paths: No migration of all 54 at once; no production/API/visibility changes; no Windows tests; no loader/config duplicates; no broad shared harness, assertion weakening or ignored tests.
  expected_shape: Produce an exact 54-test partition by current subject/owner/equivalent coverage, rank coherent slices, and implement only the first slice if it is at most roughly 15 tests and one semantic hotspot. Otherwise stop at an actionable audit.
  regression_matrix: Exact selected historical names and partition accounting; selected tests nonzero; full permissions-service suite; loader 14/14 and network approval guardians; affected downstream consumers; permissions lib check; debug app-server build only for dependency/production surface changes; fixed reviewer Pass; rustfmt and `git diff --check`.
  next_action: None for this slice; retain the remaining ranked 47 tests as separate bounded follow-ups. Test-only change requires no Capsule build or runtime restart.
  validation: Exact ownership partition accounts for all 54 remaining main-file tests without overlap: shell parsing 3, heredoc 7, precedence/host/approval 6, granular/profile decisions 11, heuristics/requested-prefix integration 6, manager persistence 2, proposed-amendment integration 6, multi-segment bypass 2, direct requested-amendment helper 7, and dangerous-command fallback 4. Exact-name and semantic searches found no current equivalent for the selected direct-helper slice. Restored only its seven historical tests beside `derive_requested_execpolicy_amendment_from_prefix_rule` in `permissions-service/src/exec_policy.rs`; the local synchronous fixture matches the historical `Policy::empty`, command, fallback and `MatchOptions` inputs, and no production, API, visibility, dependency or lockfile change was made. The fixed reviewer passed both the initial semantic review and the final one-file diff with no findings. Selected filter passed 7/7; full permissions-service passed 39/39; loader guardian passed 14/14; network approval guardian passed 16/16; command-service unified-exec downstream tests passed 25/25; permissions-service lib check passed. Package rustfmt exposed pre-existing cross-file/import ordering drift, so all unrelated formatter changes were restored and the added module retained canonical formatting; final `git diff --check` passed and the code commit contains only the owner test file. PM merged by Git as canonical `7259e02cf` and reran the complete canonical permissions-service suite successfully at 39/39. App-server build was not required because production/dependency surfaces are unchanged.
  commit: owner `5ad3450ed`; owner progress `a4f109d3e`; canonical merge `7259e02cf`.

- id: code-health-53-config-schema-fixture-drift
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `fix/code-health-53-config-schema-fixture-drift`
  task_type: backend_schema_contract_repair
  depends_on: canonical `4230a958d`
  files: config-service schema generation test, its authoritative fixture, and only the directly owning schema/type source if evidence proves production stale
  base_commit: `b6530a62c`
  status: canonical_merged_complete
  design_intent: Restore the config-service full suite by reconciling the single schema fixture drift against the authoritative current config contract, without mechanically accepting an unintended schema change.
  current_problem_model: `runtime::schema::tests::config_schema_matches_fixture` is the only failure in the 494-test config-service suite; all other 493 tests pass when it is skipped. The exact diff and originating type/schema change have not yet been classified.
  invariants: Published config schema and deserialization semantics remain aligned; fixture updates must be generated from and explained by intentional current source, and production changes require evidence that the source rather than the fixture is stale.
  prohibited_paths: No blind snapshot regeneration, broad schema rewrite, unrelated config formatting cleanup, assertion weakening, ignored test or bundling exec-policy coverage.
  expected_shape: Reproduce and capture the exact fixture diff, trace every changed field to current source/history, decide source-stale versus fixture-stale, then update only the stale side with the repository's canonical generator or minimal source repair.
  regression_matrix: Exact schema test; full config-service 494/494; schema generation/check command if distinct; config-service lib check; affected serialization/deserialization tests; debug app-server build only if production schema/type changes; fixed reviewer Pass; rustfmt and `git diff --check`.
  next_action: None; fixture-only repair requires no app-server build, Capsule or runtime restart.
  validation: The exact failing test and canonical generator diff showed only two semantic drifts. `instruction_files.items` changed from an inline string schema to the generated `#/definitions/AbsolutePathBuf` reference; authoritative `ConfigToml::instruction_files` has been `Option<Vec<AbsolutePathBuf>>` since `38eb0575bf`, and current serde/local-loader tests prove relative strings are resolved against the config base. The reference remains schema-compatible with string input. `model_auto_compact_ratio` changed from describing a fraction of the explicit limit to a fraction of the context window used only when the explicit limit is absent; `1aa294d65f` intentionally changed both that source documentation and `AutoCompactPolicy::trigger` semantics but omitted the fixture refresh. The remaining diff was canonical key ordering and the generator's trailing-newline convention. Only `config/config.schema.json` changed, generated by `codex-write-config-schema`; no production, type or test code changed. Fixed reviewer returned Pass with no findings. Exact schema test passed 1/1; instruction-file serde and project-relative resolution tests passed 1/1 each; config ratio deserialization passed 1/1; three affected compact-policy algorithm tests passed 1/1 each; full config-service passed 494/494; config-service lib check passed. A distinct temp-output generator run matched the committed fixture byte-for-byte with identical SHA-256 `6cbd52a6e17302ac9f3977e334f875255fbfd73be3f50ba03565ebec5d6dbafd`. JSON parse and `git diff --check` passed. PM merged by Git as canonical `26fe7f8df` and reran the complete canonical config-service suite successfully at 494/494.
  commit: owner `5b3d56633`; owner progress `5fba81f42`; canonical merge `26fe7f8df`.

- id: code-health-52-config-exec-policy-test-ownership
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `refactor/code-health-52-config-exec-policy-test-ownership`
  task_type: backend_test_ownership_recovery
  depends_on: code-health-49 canonical `ca84124bc`
  files: historical execpolicy-loader tests whose current production subjects are owned by config-service/config assembly, plus only the current owning test modules and directly necessary dev-only fixtures; loader/runtime/manager/Windows production excluded
  base_commit: `f8abeee4e`
  status: canonical_merged_complete
  design_intent: Recover the next bounded set of lost exec-policy tests at their current config owner, preserving config trust/layer/requirements semantics without recreating the deleted cross-layer loader test monolith.
  current_problem_model: code-health-49 restored exactly 14 loader-owned tests from the historical 75+5 suite. The audit identified a separate approximately eight-test config-owner group that remains absent or needs current-equivalent mapping; its exact subjects, owners and duplicate coverage must be proven before edits.
  invariants: Current config layer precedence, trust filtering, project/user/system ownership, requirements propagation and exec-policy enable/ignore semantics remain unchanged; equivalent existing coverage is not duplicated.
  prohibited_paths: No blind migration by historical file location; no production refactor/API/visibility change; no config-service dependency cycle; no loader/runtime/manager/Windows tests; no weakened assertions, ignored tests or speculative shared harness.
  expected_shape: Enumerate every candidate historical config test with current production subject and equivalent-coverage search, choose the smallest exact missing set, then mechanically adapt it into current owning modules. If no missing coverage remains, deliver a deletion/no-migration proof instead of adding tests.
  regression_matrix: Exact historical-to-current mapping and selected count; owning config-service full suite and relevant filters; permissions loader 14/14 guardian; affected downstream exec-policy consumers; owning lib check; debug app-server build if dependencies or production compile surface changes; fixed reviewer Pass; rustfmt and `git diff --check`.
  next_action: None; test-only ownership repair requires no Capsule or runtime restart. Track the pre-existing config schema fixture drift as a separate repair candidate.
  validation: Exact attribute extraction found 76 main-file tests at `84780e92c0^` rather than the brief's estimated 75, plus the separate Windows 5. Ownership mapping is exact: code-health-49 already owns 14 loader tests; 8 missing config-owner tests were selected; the other 54 main-file tests belong to permissions runtime/manager and remain a separate non-config tranche; Windows 5 remain excluded. The selected set is the four `child_uses_parent_exec_policy` layer/ignore/requirements comparisons plus `ignore_user_config_keeps_user_policy_files` and the three project trust/warning tests. The former now live beside `child_uses_parent_exec_policy` in `runtime/layer_stacks.rs`; the latter live in `runtime/config_loader_tests.rs` and exercise ConfigBuilder/local-loader assembly through the existing permissions-service dev dependency. No production, API, visibility, dependency or lockfile change was made. The fixed reviewer passed the initial diff, the public manager/loader compile adaptation and the final formatting-only diff with no findings. All eight selected tests passed individually at 1/1; config exec-policy filter passed 15/15; code-health-49 loader guardian passed 14/14; thread-service child inheritance consumer passed 1/1; config-service lib check passed. Config-service full suite ran 494 tests and exposed only the unrelated existing `runtime::schema::tests::config_schema_matches_fixture` fixture drift; rerunning with that one test skipped passed 493/493. `layer_stacks.rs` rustfmt and `git diff --check` passed. Whole `config_loader_tests.rs` rustfmt remains red only on four pre-existing regions outside this diff, which were left untouched to avoid churn. The first exact attempt compiled zero tests because the historical private `load_exec_policy` path is no longer exported; it was replaced without production visibility changes by public `ExecPolicyManager::load` plus `StarlarkExecPolicyLoader`, reviewed, and all subsequent validation passed. PM merged by Git as canonical `a9bc8a7b9`, reran the canonical exec-policy filter at 15/15, then ran the full config-service suite with only the known schema-fixture test skipped at 493/493.
  commit: owner `e02960b84`; owner progress `cd30ff094`; canonical merge `a9bc8a7b9`.

- id: code-health-51-plugin-mentions-contract
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `fix/code-health-51-plugin-mentions-contract`
  task_type: backend_contract_test_repair
  depends_on: canonical `a3ecc9aec`
  files: plugin-service mentions rendering tests and, only if current authoritative contract proves necessary, the directly owning renderer/prompt text; manager/connectors/plugin runtime behavior excluded
  base_commit: `a3ecc9aec`
  status: canonical_merged_complete
  design_intent: Resolve the two known plugin mentions expectation drifts by identifying the current authoritative visible-capability and skill-naming contract, then making the smallest evidence-backed repair without blindly blessing or reverting production behavior.
  current_problem_model: The plugin-service full suite passes 208/210. `render_explicit_plugin_instructions_returns_none_without_visible_capabilities` expects no output but production returns skill-prefix guidance; `render_plugins_section_includes_descriptions_and_skill_naming_guidance` expects `for that turn` while production renders `for the task`.
  invariants: Actual plugin capability visibility, explicit-mention behavior, skill naming guidance and provider-visible instruction meaning remain coherent; assertions must validate semantics rather than incidental prose.
  prohibited_paths: No automatic expectation update merely to green tests; no broad prompt rewrite, plugin manager/runtime change, snapshot weakening, ignored tests or bundling unrelated plugin failures.
  expected_shape: Trace the two render paths and their callers/history, determine intended current contract for hidden capabilities and turn-vs-task scope, then change only the stale side of the contract. Prefer a test-only repair if production behavior is demonstrably intentional.
  regression_matrix: Both failing tests execute and pass; full plugin-service suite; relevant explicit mention/skills filters; plugin-service lib check; debug app-server build if production code changes; fixed reviewer Pass; target rustfmt and `git diff --check`.
  next_action: None; test-only repair requires no Capsule or runtime restart.
  validation: Both failures were reproduced as one actually executed test each. Call-path and history evidence proved both expectations stale: the fixture has `has_skills: true`, so skill-prefix guidance remains a visible capability without MCP servers/apps; the authoritative available-plugin instructions have always scoped explicit triggering to `for that turn` and missing/blocked capability fallback to `for the task`. The repair changes only `mentions_tests.rs`: it replaces a brittle full-prompt equality with assertions for the wrapper, plugin description, skill naming, trigger scope and missing/blocked scope, and renames the skill-only case to assert the prefix while excluding MCP/apps lines. Fixed reviewer `/self/owner_dev_3/reviewer` returned Pass with no findings or coverage gaps. Post-review validation passed: both exact tests 1/1 each, mentions 9/9, skills filter 3/3, full plugin-service 210/210, plugin-service lib check, target-file rustfmt check and `git diff --check`. Whole-workspace `cargo fmt --all -- --check` remains red only on unrelated pre-existing formatting diffs in agent-runtime and analytics; the changed file passes independently. PM merged by Git as canonical `eb989116e` and reran the full canonical plugin-service suite successfully at 210/210. No production code changed, so app-server build and Runtime Capsule/restart are not required.
  commit: owner `e0199da7e`; owner progress `7cdf4b380`; canonical merge `eb989116e`.

- id: code-health-46-plugin-service-manager-test-paths
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `fix/code-health-46-plugin-service-manager-test-paths`
  task_type: backend_test_infrastructure_repair
  depends_on: canonical `317872075`
  files: `codex-rs/plugin-service/src/manager_tests.rs` split test-submodule declarations only; production manager/API, individual test bodies and other services excluded
  base_commit: `317872075`
  status: canonical_merged_complete_with_known_failures
  design_intent: Restore the plugin manager's owning test target by explicitly attaching the five existing split test files to the path-overridden harness, so cache/install/load/marketplace/project-scope behavior is again compiled and executed at its current owner.
  current_problem_model: `manager.rs` loads `manager_tests.rs` through `#[path = "manager_tests.rs"] mod tests`, while `dbb995ef03` split roughly 3,026 lines into `src/manager_tests/{cache_refresh,install_and_read,load_and_summary,marketplaces,project_scope}.rs` but left bare child `mod` declarations. Rust resolves those children as nonexistent `src/{name}.rs`, producing five E0583 errors; subsequent unused imports are cascading artifacts, not dead-surface evidence. Production lib compilation passes.
  invariants: Preserve every existing plugin manager test body, cache/install/read/load/summary/marketplace/project-scope behavior, production manager/API and app-server/thread-service consumers.
  prohibited_paths: No production changes; no moving or rewriting tests; no deletion based on cascading warnings; no disabling modules/tests, warning suppression, dependency changes, broad facade restoration or bundling another service blocker.
  expected_shape: Add the narrow correct explicit path ownership for exactly five child modules in one harness file. The first recompile exposed one same-root-cause stale parent `pretty_assertions::assert_eq` import with zero parent callers that leaked through `use super::*` and made 66 child assertions ambiguous; PM approved deleting that one import while preserving every assertion body. Any further second-order errors/failures must be classified and reported before additional edits.
  regression_matrix: plugin-service all-target no-run and full suite; five manager subdomain filters if useful for attribution; plugin-service lib check; direct thread-service plugin/connector smoke; debug app-server build; `git diff --check`; fixed reviewer Pass.
  next_action: None for this tranche. Track the two mentions expectation drifts and unattached connector tests as separate follow-up candidates; no Capsule build/restart.
  validation: The single-file repair adds explicit paths for all five existing split manager test modules. Restoring those modules exposed one same-root second-order compile error: the split left a parent-level `pretty_assertions::assert_eq` import with zero parent callers, and each child imported it through `use super::*`, making all 66 child `assert_eq!` calls ambiguous with the prelude macro. PM approved deleting that one stale parent import; no child body, dependency or production code changed. The fixed reviewer passed both the path-only diff and the complete six-line ownership repair. `cargo test -p plugin-service --all-targets --no-run` passed. The five restored subdomains executed successfully: cache refresh 11/11, install/read 16/16, load/summary 14/14, marketplaces 7/7 and project scope 1/1, for 49/49 restored manager tests. The full plugin-service suite is explicitly not green: 208/210 passed, with two unrelated failures in the already reachable `mentions_tests.rs` (`render_explicit_plugin_instructions_returns_none_without_visible_capabilities` now receives skill-prefix guidance, and `render_plugins_section_includes_descriptions_and_skill_naming_guidance` expects `for that turn` while production renders `for the task`). Those semantic/copy expectation drifts are a separate follow-up candidate and were not modified or weakened. Plugin-service lib check passed. The attempted `connectors_tests::` thread-service filter ran zero tests because that file is currently not attached to the test target; two attached session smokes that construct `PluginsManager` passed. Debug app-server build and `git diff --check` passed. PM resolved only the progress-file conflict, merged by Git and reran the restored canonical `manager::tests` filter; it exited successfully with the recovered manager tests passing.
  commit: owner `11a06ca18`; owner progress `1d540a016`; canonical merge `87a2e6da6`

- id: code-health-47-connectors-test-owner-migration
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `refactor/code-health-47-connectors-test-owner-migration`
  task_type: backend_test_ownership_migration
  depends_on: canonical `30c51b846`
  files: move the 24 app policy/config tests from `thread-service/src/connectors_tests.rs` to an mcp-service app-tools test owner, move the 3 connector-ID/tool-suggest tests to the mcp-service connectors test owner, and delete the thread-service orphan; production code and dependencies excluded
  base_commit: `30c51b846`
  status: canonical_merged_complete
  design_intent: Reattach all 27 unique connector tests to the crates/modules that now own the production behavior, eliminating a 1,048-line zero-owner thread-service orphan without losing coverage or reviving the deleted thread-service connector facade.
  current_problem_model: History shows connectors production and tests moved together through core, session-runtime and thread-service until `3602a14ef4` deleted `thread-service/src/connectors.rs` and moved production behavior into mcp-service but left `connectors_tests.rs` behind. The orphan had 27 unique tests and no module declaration. Current owners are `mcp-service/src/app_tools.rs` for 24 policy/config/approval tests and `mcp-service/src/connectors.rs` for 3 connector-ID/tool-suggest tests; no exact duplicate coverage exists. The original 26 = 23 + 3 audit count was corrected during fixed review by comparing the exact base and migrated test-name sets.
  invariants: Preserve all 27 test bodies and assertions except mechanical owner/import/fixture adaptation; production app policy, connector discovery, plugin/session/tool behavior and shared schema remain unchanged; private connector-ID helper tests stay within the owning module boundary.
  prohibited_paths: No blind reattachment in thread-service; no production logic, visibility or API changes; no test deletion or assertion weakening; no broad connector refactor; no restoring removed facade; no production dependency added only for tests; no unrelated formatting.
  expected_shape: Add a test module declaration beside mcp-service app-tools, mechanically migrate/adapt the 24 app-tools tests to a sibling test file, place/adapt the 3 connector tests within the existing connectors test owner, then delete the thread-service orphan. Existing mcp-service mocks and test-support dependencies are sufficient.
  regression_matrix: All 27 migrated tests enumerate and pass under mcp-service; full mcp-service suite; thread-service connector/plugin consumer smokes or closest attached owners; mcp-service lib check; debug app-server build; exact old-file/old-owner search; `git diff --check`; fixed reviewer Pass.
  next_action: None. Test-only owner migration requires no Capsule build or restart.
  validation: The fixed reviewer passed the exact migration with no findings and corrected the base count to 27: 24 app-tools bodies are byte-for-byte unchanged below their adapted imports, while the 3 connector tests retain their configs and assertions and replace only the empty concrete plugin manager/dummy auth fixtures with existing `DisabledPluginRuntime` and an equivalent direct `CodexAppsAuthContext`. No Cargo dependency, production logic, API or visibility changed. The 24 app-tools tests passed 24/24 and the 3 connector tests passed 3/3. Full mcp-service passed 143/143; mcp-service lib check passed. Attached thread-service consumer smokes passed 1/1 guardian apps/plugins plus 2/2 connector-selection tests. Debug app-server build and `git diff --check` passed. PM resolved only the progress-file merge conflict, merged by Git and reran the full mcp-service suite on canonical; all 143 tests passed. Only pre-existing dead-code, deprecated-field, linker-size and future-incompatibility warnings appeared.
  commit: owner code `a2a9a687f`; owner progress `2acf67594`; canonical merge `e7ed473b5`.

- id: code-health-48-approval-service-test-contract
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `fix/code-health-48-approval-service-test-contract`
  task_type: backend_test_contract_cleanup
  depends_on: canonical `20fa9ed1b9d8af5a6b018fc86802576f822e6190`
  files: approval-service test-only dependency/import repair and stale `DeferredNetworkApproval` fixture construction in `src/network.rs`/`network_policy.rs`; production approval behavior and approval-service-api contract excluded
  base_commit: `20fa9ed1b9d8af5a6b018fc86802576f822e6190`
  status: canonical_merged_complete
  design_intent: Restore approval-service's owning test target while removing its obsolete direct private-field deferred-approval construction path, so tests exercise the current API-owned constructor/finish contract rather than recreating an old implementation.
  current_problem_model: The service test target has six first errors: missing direct test dependencies for `core_test_support` and `pretty_assertions`, plus `network.rs` tests that construct the old `DeferredNetworkApproval { finish_outcome: OnceCell }`. The current type is owned by approval-service-api with private fields, `DeferredNetworkApproval::new(..., Arc<dyn SessionNetworkApprovalApi>)`, and no-argument `finish()`. Production libs compile and use the API-owned contract through thread-service/tool-service.
  invariants: Preserve network approval resolution, registration/token identity, allow/deny outcomes, policy precedence and production callers; test dependencies remain dev-only and minimal.
  prohibited_paths: No production API/visibility changes; no making private fields public for tests; no restoring `OnceCell` construction; no production dependency added solely for tests; no disabling/deleting behavior tests, warning suppression, broad approval refactor or unrelated service fixes.
  expected_shape: Add only missing direct dev dependencies already required by the tests, replace stale direct construction with the public API-owned constructor and the narrowest mock of `SessionNetworkApprovalApi`, update finish invocation to current contract, and delete now-orphaned imports/helpers. If equivalent behavior is already authoritatively covered in approval-service-api, prefer deleting duplicate implementation-coupled setup only with explicit coverage proof.
  regression_matrix: approval-service all-target no-run and full suite; approval-service-api focused deferred tests; thread/tool network approval focused consumers; approval-service lib check; debug app-server build; exact stale constructor/import search; `git diff --check`; fixed reviewer Pass.
  next_action: None. Pure test/dev-dependency cleanup requires no Capsule or runtime restart.
  validation: Reproduced the six expected owning-target errors, then added only the directly imported `core_test_support` and `pretty_assertions` workspace packages as dev-dependencies; Cargo.lock records only those two existing package memberships. Replaced the obsolete private-field/OnceCell fixture with `DeferredNetworkApproval::new` and no-argument `finish`, reusing the real `Arc<NetworkApprovalService>` owner rather than adding a 59-line trait mock. The test preserves registration/token checks, denial propagation and active-call consumption while deliberately dropping the obsolete repeated-finish cache assertion. Final diff is +21/-18 across Cargo.toml, Cargo.lock and one test module, with no production API/logic change. Fixed reviewer passed both the initial and reduced designs; reduced-diff re-review found no blocking findings or coverage gaps. Approval-service all-target no-run passed and the full suite passed 7/7. The approval-service-api deferred filter compiled and ran 0 tests because that crate currently has no deferred tests. Thread-service consumer lib-test compilation passed; its network_approval filter also has 0 matching tests. Codex-tool-service passed 109/109. Approval-service lib check and debug app-server build passed. Exact stale search for `finish_outcome`, `OnceCell`, direct deferred struct construction and old `finish(&...)` returned zero matches. Target-file rustfmt check and `git diff --check` passed; workspace-wide rustfmt check remains blocked by pre-existing formatting diffs in unrelated agent-runtime/analytics files. PM resolved only the progress status conflict and merged by Git. The first canonical rerun failed during dependency compilation with `ENOSPC`, before any test executed; PM removed only 44.4 GiB of regenerable Cargo target cache from idle dev-2 and reran the same suite, which passed 7/7. Existing untracked renderer/design assets and installed Capsules remained untouched.
  commit: owner `eb92662a3`; owner progress `98e4a0f97`; canonical merge `0e77dd872`.

- id: code-health-49-permissions-exec-policy-test-ownership
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `refactor/code-health-49-permissions-exec-policy-loader-tests`
  task_type: backend_test_ownership_recovery
  depends_on: code-health-50 canonical `48de923c9`
  files: `permissions-service/src/exec_policy_loader/tests.rs` (or an equivalent explicit test-only module path), and only directly necessary permissions-service dev-dependencies; production loader behavior/API and non-loader historical tests excluded
  base_commit: `996b009e0`
  status: canonical_merged_complete
  design_intent: Restore a narrow current-owner test suite for the async permissions exec-policy loader, eliminating its missing module target without reviving the historical cross-layer monolith.
  current_problem_model: `84780e92c0` migrated the production loader into permissions-service and retained `mod tests;`, but deleted the old crate's 75-test file plus 5 Windows tests without migrating the target. Exactly 14 historical tests directly cover the current loader's I/O, parsing, overlays and layer filtering; the remainder belong to current config/runtime/manager/Windows owners.
  invariants: Production exec-policy config/runtime behavior, permissions APIs, policy enforcement and shared schema remain unchanged; historical loader assertions stay equally strong and non-loader coverage remains outside this tranche.
  prohibited_paths: No deletion of `mod tests`; no blind resurrection of the 75+5 historical monolith; no Tokio feature change, production refactor, production visibility/API expansion, warning suppression, config-service dependency cycle, weakened parser-error assertions or cross-service bundle.
  expected_shape: Mechanically recover only the approximately 14 historical tests that directly own current async loader I/O, parse errors/formatting, rules subdirectory behavior, requirements overlay, host executable preservation and layer filtering. Adapt them to current names and fixtures without broad helpers or new abstractions. Add at most proven-necessary `codex-config-requirements` and/or `toml` dev-dependencies.
  regression_matrix: Exact migrated names/count mapped to the historical selected set; full permissions-service all-target no-run and suite; network approval tests execute; requirements/ignore-rules coverage executes; thread-service guardian exec-policy and managed-network-proxy consumers; permissions-service lib check; debug app-server build; stale missing-path/old-crate search; target rustfmt and `git diff --check`; fixed reviewer Pass.
  next_action: None; test-only change requires no Capsule build or restart.
  validation: Added a 478-line child test module with the exact historical 14-test name set and only current import/fixture path adaptations. Parser location/message assertions remain intact; requirements overlay tests independently prove denied-network-domain merge and host-executable preservation. The only new dev dependencies are `codex-config-requirements` for requirements stack construction and `toml` for `ConfigLayerEntry` values; Cargo.lock only records those existing workspace packages. Fixed reviewer passed with no findings. Permissions all-target no-run passed; full permissions suite passed 32/32, with loader 14/14 and network approval 16/16 separately proven. Config requirements exec-policy passed 9/9 and ignore-rules stack propagation 1/1. Thread-service guardian exec-policy and both managed-network-proxy consumers each passed 1/1. Permissions lib check and debug app-server build passed. The new test file passed target-only rustfmt check; crate-wide rustfmt remains blocked by pre-existing production import ordering outside this diff. Old execpolicy-loader ownership search, exact 14-count check and `git diff --check` passed. PM merged by Git as canonical `ca84124bc`, reran the permissions-service full suite at 32/32, and reran the three downstream thread-service consumers with their exact full test paths at 1/1 each. An initial PM attempt using short names with `--exact` ran 0 tests and was explicitly discarded before the successful reruns.
  commit: owner code `ac6596b0e`; owner progress `246fdef6a`; canonical merge `ca84124bc`.

- id: code-health-50-permissions-test-tokio-boundary
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `fix/code-health-50-permissions-test-tokio-boundary`
  task_type: backend_test_dependency_boundary
  depends_on: canonical `b0db2f41b`
  files: permissions-service Cargo test-only Tokio feature declaration and directly affected network-approval test compilation only; production Tokio features and test bodies excluded
  base_commit: `b0db2f41b`
  status: canonical_merged_complete
  design_intent: Make the existing 11 network approval async tests compile through an explicit dev-only Tokio macros boundary, without enabling macros in the production dependency or rewriting test bodies.
  current_problem_model: permissions-service production Tokio dependency enables `rt`, `sync` and `fs`, while `network_approval.rs` has 11 `#[tokio::test]` tests. All-target test compilation therefore fails at macro resolution. This is independent of the missing exec-policy loader test file.
  invariants: Production Tokio feature set, network approval behavior, all 11 test bodies and runtime semantics remain unchanged.
  prohibited_paths: No production feature expansion; no test annotation/body rewrite unless Cargo proves a dev-only feature declaration cannot work; no loader-test migration in this tranche; no unrelated dependencies, warning suppression or service changes.
  expected_shape: Add the narrowest dev-only Tokio feature declaration following workspace conventions, with only the macros/runtime features required by the existing tests; update lock metadata only if Cargo requires it.
  regression_matrix: permissions-service all-target no-run past all 11 macro errors; existing network approval tests execute; permissions-service lib check proves production build; debug app-server build; Cargo feature inspection; `git diff --check`; fixed reviewer Pass.
  next_action: None; code-health-49 may resume from canonical `48de923c9`. Test-only change requires no Capsule build or restart.
  validation: The fixed reviewer first found that `macros` alone was insufficient because bare `#[tokio::test]` defaults to the multi-thread runtime; the owner added the minimal dev-only `macros` plus `rt-multi-thread` feature pair, and the same reviewer returned Pass. The production dependency remains exactly `rt`, `sync` and `fs`; `cargo tree -e normal,build` showed no production `macros` or `rt-multi-thread`, while the test feature graph showed both. `cargo test -p permissions-service --all-targets --no-run` advanced past all 11 macro errors and stopped only at the known missing `exec_policy_loader/tests.rs` E0583. With a temporary untracked empty loader test module, the network-approval owner filter passed 16/16, including all 11 async tests; the temporary file was then deleted. Permissions-service lib check, debug app-server build and `git diff --check` passed. PM merged the owner commits by Git as canonical `48de923c9`, then reran `cargo check --manifest-path codex-rs/Cargo.toml -p permissions-service --lib`; it passed in 22.96s. No lockfile, test body, annotation, production feature or other dependency changed.
  commit: owner code `cdc1a718d`; owner progress `94605a4f5`; canonical merge `48de923c9`.

- id: code-health-21-tool-service-test-harness
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `code-health-21-tool-service-test-harness`
  task_type: backend_test_infrastructure_cleanup
  depends_on: canonical `2bc493c3366517f8e09d36af741d483f1c3b76a1`
  files: `codex-rs/tool-service` test-only dependencies/imports/mocks/helpers and directly affected focused tests; production tool schemas/dispatch/runtime behavior excluded unless required by evidence
  base_commit: `2bc493c3366517f8e09d36af741d483f1c3b76a1`
  status: canonical_merged_complete
  design_intent: Remove the long-standing codex-tool-service unit-test compile exception so tool schema/domain changes can be validated in their owning crate instead of relying on production lib checks and indirect downstream tests.
  current_problem_model: Multiple accepted changes since August report that `cargo test -p codex-tool-service <filter>` cannot compile because the test-only target has missing dev dependencies, stale imports and missing mock trait methods, while `cargo check -p codex-tool-service --lib` and app-server builds pass. The exact current error set must be reproduced and classified before edits.
  invariants: Production tool schemas, dispatch behavior, capability boundaries and runtime dependency ownership remain unchanged; test-only support must follow current narrow service traits rather than recreate removed broad facades; the full crate test target must compile, not merely one filtered test hidden behind another compile failure.
  prohibited_paths: No disabling tests, broad `allow` attributes, feature-gating broken modules away, restoring deleted runtime facades, adding production dependencies solely for tests, weakening assertions or opportunistic production refactors.
  expected_shape: Reproduce the authoritative current failures; rank them by shared root cause; apply the smallest coherent test-only dependency/import/mock updates; delete obsolete helpers/imports when superseded; add a regression guard only where needed to prevent recurrence.
  regression_matrix: Full codex-tool-service test target compiles and runs; previously blocked multi-agent/runtime-state/host-lifecycle/agent-role/tool-spec filtered tests execute; production lib check and debug app-server build pass; dependency additions are dev-only and minimal; no production behavior diff.
  next_action: None; no Runtime Capsule delivery is required because the change is test-only.
  validation: Authoritative before `cargo test --manifest-path codex-rs/Cargo.toml -p codex-tool-service --no-run --message-format short` failed with four harness-drift groups: missing direct test dependencies (`codex-features`, `pretty_assertions`), stale crate-root imports/removed broad planner symbols, a missing `CommandServiceSessionState::running_processes_for_thread` mock method, and obsolete hand-written broad goal capability mocks/current `GoalServiceApi` drift. The cleanup adds only dev dependencies, imports current owner crates directly, reuses `thread_service::test_support`, completes narrow mocks with panic-on-unexpected behavior, and deletes tests/helpers whose production subjects were removed. Fixed reviewer returned Pass twice, including the follow-up payload/assertion/deleted-test fixes. After: no-run passed; focused `multi_agents` 17/17, `runtime_state` 4/4, `host_lifecycle` 6/6 and `agent_role_load` 1/1 passed; full `codex-tool-service` 109/109 passed; `cargo check --manifest-path codex-rs/Cargo.toml -p codex-tool-service --lib` and `cargo build --manifest-path codex-rs/Cargo.toml -p app-server --bin app-server` passed; package-scoped rustfmt and `git diff --check` passed. Production schemas, dispatch, runtime behavior and dependency ownership are unchanged.
  commit: owner `0026947bb` (`test: repair tool service test harness`); owner progress `567d43c0f`; canonical merge `a45fd35afb`

- id: computer-use-cross-app-input
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `fix/computer-use-windowserver-visibility`
  task_type: complex_runtime_tool_feature
  depends_on: installed exact-window coordinate fallback at canonical `59a32d9748dbde06e688f3221e53af5d606d5a36`
  files: Computer Use native keyboard/text dispatch, exact-recipient verification, public action schema/results and focused tests; UI redesign and OS security bypasses excluded
  base_commit: `9bc9123d02f7de43be11521848267855be1b86b2`
  status: installed_effective
  design_intent: Make Computer Use useful across ordinary desktop applications as a complete task capability rather than an isolated click primitive. Prefer semantic AX operations when available; when an exact foreground window lacks usable AX content, provide narrowly verified keyboard text entry, submission and common key actions without turning the tool into unbound global input.
  current_problem_model: The accepted exact-window coordinate fallback can create and focus a new ChatGPT/Codex conversation, but its AX-poor composer exposes no writable element. `setText` cannot match it and `pressText` is a semantic control press rather than text entry, so the real workflow stops before typing or submitting. Similar AX-poor Electron, canvas, game-streamed and custom-rendered apps need a safe input fallback. The implementation must distinguish event delivery from application consumption and must account for focus changes, IME/composed Unicode text, secure input and protected system surfaces.
  invariants: Every keyboard side effect remains bound to a fresh exact app/window observation and verified foreground/focused recipient immediately before and after dispatch; target PID/window/geometry and policy/confirmation remain authoritative; AX-rich writable/pressable paths retain priority; text is redacted from audit/trace where existing contracts require it; secure text fields, password entry, system permission dialogs, background/occluded/stale/recreated targets and recipient changes fail closed; success proves dispatch plus recipient stability, never application consumption.
  prohibited_paths: No AppleScript/System Events, shell typing, cliclick, clipboard/paste substitution without an explicit separately reviewed contract, app-name special cases, blind global CGEvent posting, target activation/raise inside Computer Use, system-pointer movement, fake success, broad persistence/state-machine work or weakening permissions/binding/recipient gates.
  expected_shape: First produce a ranked capability matrix from current code and lightweight primary-reference research, then implement the smallest complete slice for exact-window text entry plus submit/common key actions. Reuse the existing verified keyboard recipient proof and coordinate fallback safety boundary; add only the minimal typed action/schema necessary. If Unicode/IME-safe injection cannot be proven with public APIs, return a typed limitation rather than silently degrading to keycode approximation.
  regression_matrix: AX writable setText and semantic press remain preferred; AX-poor foreground exact-window ASCII and Unicode text entry; submit/Enter and common navigation/modifier key actions; focus/recipient changes before/during/after dispatch; stale observation/geometry/window recreation; background/occluded/minimized/closed target; secure input/password/system dialog; permission denied/confirmation blocked; partial composition or dispatch failure; redaction and compact budgets; cursor/action evidence; native/JS schema parity; real installed smoke across ChatGPT/Codex plus at least two different ordinary apps.
  next_action: None for P0. Keep IME composition, dead-key/layout-aware typing and any clipboard contract as separately designed follow-ups.
  validation: Owner completed bounded Apple public-header/reference research and implemented the P0 slice: fresh geometry-bound `typeText` Unicode event payload, Enter/Escape/Tab/arrows and limited modifier hotkeys; exact foreground PID/window recipient, full-target WindowServer occlusion, permission, secure-input and pre/post recipient gates; AX `setText`/`pressText` priority and semantics retained; paste remains unsupported; success remains `consumptionAcknowledged=false`. Fixed reviewer completed five review rounds and final Pass after visibility, diagnostics redaction, Quartz multi-display coordinates, evidence naming, alpha threshold and native/JS schema parity fixes. PM merged at canonical `2ab88bd9a947e9dcb4224582c1ee8134fbca88af`; initial Capsule `sha256:a9845cbc11057e2cd92c103beff7301b6fa13020958c9745325935a070f887b7` exposed a safe installed false positive where WindowServer cursor window 4 blocked full-window visibility. Follow-up owner probe identified the surface by public metadata; reviewed fix `fd4e3ef44fb61b1c00d5519685eb4dca14efcefb` ignores only an onscreen read-only buffered `Window Server` / `Cursor` surface at the public cursor layer with positive bounds no larger than 512x512. Missing/mismatched metadata, app lookalikes, wrong-layer/non-cursor/oversized WindowServer surfaces and ordinary intersecting windows still block. PM merged the fix at canonical `85c957f79e803e7afc3769c7f3f7443e26b61bc2`; canonical native 18/18, manager, JS MCP and production build passed. Complete Capsule `sha256:8e4fcc60ba8562297d7ddce2ae242d9b628850c8c4fd857926c06e23bdc1dacc` was activated by restart `call_4deb8054e17844c38048279c22a784ac`; control revision 313141 reports matching current/active/payload identity, phase running, payload PID 48559 and no failure. Installed smoke passed dispatch contracts in three apps: ChatGPT/Codex PID 16872/window 416674 completed exact coordinate focus, redacted Unicode `typeText` and Enter with stable initial/before/after recipient; Firefox PID 57953/window 402817 completed Command-L, redacted Unicode `typeText` and Escape without navigation; Finder PID 3590/window 314553 completed Command-F and redacted Unicode `typeText`, then correctly blocked Escape with `executed:false` after Finder introduced a new foreground search surface. All successful actions retained `consumptionAcknowledged=false`; no application-consumption claim is made. Every Computer Use session/overlay was stopped.
  commit: owner `b44b3c85bc9c67e84b22fb996409ef32391cea94`; initial canonical merge `2ab88bd9a947e9dcb4224582c1ee8134fbca88af`; visibility fix `fd4e3ef44fb61b1c00d5519685eb4dca14efcefb`; final canonical merge `85c957f79e803e7afc3769c7f3f7443e26b61bc2`

- id: computer-use-exact-window-coordinate-click
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `feature/computer-use-coordinate-click`
  task_type: complex_runtime_tool_feature
  depends_on: canonical `eb9ad817f`; installed Computer Use exact-binding and post-action visual contracts
  files: Computer Use native/helper coordinate click dispatch, model-visible action schema/result compaction, exact-window virtual cursor lifecycle and focused tests; JS orchestration, scroll, drag, keyboard/hotkey and UI design excluded
  base_commit: `eb9ad817f`
  status: installed_effective
  design_intent: Restore the user-requested real coordinate click for applications whose content Accessibility tree is unavailable, while keeping every click bound to an exact observed application/window and producing truthful typed dispatch and post-action evidence.
  current_problem_model: `computer.act` accepts x/y, but `coordinateClick` currently requires the point to resolve to an actionable AX element. Codex exposes only `AXWindow`, so exact-bound clicks are blocked and agents resort to unsafe global CoreGraphics scripts. The replacement must use a trusted helper dispatch only after exact PID/window identity, fresh observation and geometry checks; it must not become an unbound desktop click. User also reports that the exact-window virtual cursor occasionally disappears after Computer Use; owner must locate whether host destruction, null publication, generation rejection, rebind, CSS visibility, session-id reuse or action cleanup violates the persistent cursor lifecycle.
  invariants: Exact binding token, target PID/bundle/window identity, observation generation and geometry remain authoritative; coordinates must be finite and inside the bound window; stale/background/occluded/closed/recreated targets must fail closed; every side effect passes existing confirmation/policy/audit; no target activation/raise or system pointer movement; successful dispatch returns executed/recipient evidence and same-window post-action observation/visual proof. While a session/binding is valid, the click-through normal-level overlay host and last truthful cursor state persist across observe/action/post-capture/background/occlusion; only explicit stop, target close/recreation invalidation or session teardown removes them.
  prohibited_paths: No global/unbound CoreGraphics fallback; no shell/AppleScript/cliclick; no weakening binding, geometry, permission, risk or audit gates; no fake success from event-post return alone; no JS/Node orchestration, scroll/drag/key/hotkey scope expansion, broad state machine or persistence work. No timer/keepalive masking, global always-on-top overlay, frontmost-gated rebuild, per-action host recreation or ignored generation ordering.
  regression_matrix: AX-rich click retains semantic AX action; AX-absent exact-bound foreground click succeeds through constrained coordinate dispatch; outside-window/non-finite/stale observation/geometry/window recreation/background/occluded/minimized/closed/permission denied/confirmation blocked all send no event; correct Retina/display geometry; recipient identity and audit; post-action screenshot identity; result-budget compaction retains action/status/policy/execution/limitation; native/JS schema parity. Cursor persists through start/observe/multiple act/postActionVisual, background/occlusion and workspace activation/rebind; stale generation, stop, close/recreate, concurrent/session-id reuse, blocked/unsupported action and helper reconnect retain the documented lifecycle.
  next_action: None. Resume Conversation UI redesign using the now accepted target-bound Computer Use path.
  validation: PM accepted the core implementation against the brief: semantic AX remains preferred; coordinate fallback is restricted to no-actionable-content exact hierarchy and requires fresh binding/geometry, foreground focused exact-window, point-level WindowServer visibility, Screen Recording permission and before/after recipient proof; `postToPid` reports recipient stability without claiming consumption. Cursor publication uses staged renderer commit, preserves the same trusted host across transient failure/minimization/workspace activation, and destroys only on invalid target/owner teardown. Canonical suites passed manager 147/147, overlay 56/56, native-helper 18/18 and MCP 64/64 plus production build. Initial Capsule `sha256:4e4d3e2d...` exposed a blocked-result compact evidence loss; follow-up `873f5aa5f8` fixed it and canonical MCP 65/65, manager 147/147, native 18/18 plus build passed. Second Capsule `sha256:965f6991...` restored typed policy+limitation but foreground acceptance proved the persistent overlay intercepted AX hit-test. Follow-up `3111c6cad0` now resolves only the session host-derived exact trusted overlay through WindowServer ID+owner PID+title+bounds and otherwise fails closed; canonical manager, overlay 56/56, native 18/18, MCP and production build pass. Third Capsule `sha256:92123c0ee79f945abf0d35eb78725138c2869322687362d84f50b8b241cf1f92` is `committed_active` with matching current/selected/active/payload identities, running payload/app-server and no pending selection/failure. After the user authorized foregrounding ChatGPT/Codex, PM bound exact frontmost window ID 416674 (PID 16872, bounds 0,32 1726x1083) and clicked safe blank point (900,470). The installed result remained truthfully blocked with `executed:false`, policy `target-bound-action-unsupported`, and reason `The coordinate did not resolve through a verified exact-window AX hierarchy.` The post-action target-window screenshot showed the persistent virtual cursor still visible at the requested point, so host persistence passed this blocked-path observation while verified coordinate dispatch did not. PM did not repeat the click or use any bypass and returned the exact evidence to the fixed owner for focused native hit-test/fallback rework.
  installed_attempt_4: Owner commit `1dd84b161e7f0768f187a6104b96b706b9b08dd8` recognized an independently resolved exact PID/AXWindow/window-ID containment boundary and tightened indistinguishable trusted-overlay rejection; fixed reviewer passed. PM merged it at canonical `5246d195c984779c5f364c5bd39c157546b752e3`; canonical native 18/18, manager/overlay, MCP and production build passed. Complete Capsule `sha256:6af8955c9fd2cb365b5d8a1906eb32fc94f997c52bde40c9d7cbcf02f6079775` passed schema-v2/293-entry, darwin arm64 and deep/strict signature checks. Restart `call_b6073a541601488a999c1a6409bd8887` completed `committed_active`; control revision 312471 reports matching externalCurrent/selected/activeLaunch/payloadRegistration, phase running, payload PID 30492 and previous release `sha256:92123c0e...`. PM rebound the same ChatGPT/Codex exact window with a fresh token/observation, confirmed `frontmost`, Accessibility trusted and Screen Recording granted, then clicked safe blank point (900,470) once. Result remained `executed:false` with policy `target-bound-action-unsupported` and the same hierarchy rejection; screenshot again showed the persistent cursor at the requested point. No repeated click or bypass was attempted. The prior AXWindow-boundary hypothesis was therefore insufficient or still not reached in the installed path; the next change must expose a bounded typed internal rejection reason before another behavioral fix.
  installed_attempt_5: Diagnostics-only owner commit `63644729b29a875bb9a07e83dd7f12692c83b0ca` added bounded `coordinate-hit-test-v1` rejection facts only under `includeDiagnostics`, without changing eligibility/dispatch or default compact policy+limitation. Fixed reviewer passed; canonical native 18/18, manager/overlay and MCP suites passed. Diagnostic Capsule `sha256:ff35d3dde8ed1adb69734419d025b7290cc696779388c77d0951d0624d7aa776` was installed by restart `call_4b91aba516704630a1f8f9fa681fcc97`; control revision 312599 reports matching current/selected/active release and running payload PID 32895. One frontmost exact-window click with diagnostics remained safely `executed:false` and identified the real branch: `stage=parent-traversal`, `reason=conflicting-role`, `depth=27`, at `elementRole=window`, `elementWindowId=416674`, matching target PID/window. Thus overlay identity and exact window resolution succeeded; an earlier unsupported-role node with pressable/writable flags permanently set `conflictingRole`, causing rejection even after reaching the exact window boundary. Cursor persistence remained visible. Evidence returned to the fixed owner for a narrow semantic fix.
  installed_acceptance: Owner commit `da1a309b7` narrows conflict exemption to non-direct AXGroup/AXScrollArea/AXWebArea structural ancestors whose four-dimensional bounds match the exact target AXWindow within 2pt; direct, nearest, unknown, missing-bounds and non-full-window unsupported actionable elements still fail closed, while supported AX actions retain priority. Fixed reviewer passed after three rounds; canonical native 18/18 passed and the owner had already passed manager, overlay 56/56, MCP, production build and diff checks. Canonical merge is `76a2a8d8d3381b2de9ffcc2adc4c45b98a74eadb`. Complete Capsule `sha256:8c6630b465f9f15e6e002582e6bdb0685c84272b432783a322d2141723f4e18c` was installed by restart `call_569964aa999d43089cb28fa22ca322d4`; control revision 312716 reports matching current/selected/active release, phase running, payload PID 34984 and previous diagnostic release retained. Final real ChatGPT/Codex AXWindow-only click at safe point (900,470) completed with `dispatchMode=verified-foreground-fallback`, `dispatchState=complete`, `executed:true`, stable initial/before/after exact recipient PID 16872/window 416674 and `executionEvidence.strength=recipient-stable`; `consumptionAcknowledged:false` remains truthful. A later diagnostics observe at generation 6 retained the same overlay host PID 34984/window 426010 with `state=success`, `visible:true`, and cursor (900,470). The immediate post-action screenshot alone was omitted due a typed CG initialization capture failure; dispatch and subsequent persistent-host evidence remained valid.
  commit: cursor `c6f4f628e`; coordinate click `c86a45e7b`; canonical merge `015a4dc3d`; blocked-evidence follow-up `873f5aa5f8`; follow-up canonical merge `4da95a234`; trusted-overlay hit-test follow-up `3111c6cad0`; canonical merge `02f1671b8`; exact AX window boundary follow-up `1dd84b161e7f0768f187a6104b96b706b9b08dd8`; canonical merge `5246d195c984779c5f364c5bd39c157546b752e3`.

- id: markdown-image-lightbox
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `fix/markdown-image-lightbox`
  task_type: frontend_user_visible_bugfix
  depends_on: canonical `f80260bb9`; existing Markdown local-image and Conversation ImageLightbox contracts
  files: shared image lightbox/zoom component, Conversation and Markdown image renderers, focused tests and necessary styles; IPC/security/base-path contract excluded
  base_commit: `f80260bb9`
  status: installed_effective
  design_intent: Reuse the existing accessible Conversation image lightbox for ready Markdown images without duplicating the implementation or changing image loading/security semantics.
  invariants: Local/remote loading and errors; object URL stability and exact revocation lifecycle; Markdown renderer identity; attachment lightbox behavior; keyboard/ARIA and body scroll lock; linked-image navigation semantics.
  prohibited_paths: No duplicate lightbox; no file URL or IPC widening; no system/window preview substitute; no cursor-only fake interaction; no blob rebuild/read on open-close; no broad Conversation refactor.
  regression_matrix: Local/remote click and keyboard open; all close paths; zoom/pan/copy; loading/error; blob stability/revoke; parent rerender; attachment parity; file preview and conversation Markdown; linked images; multiple images.
  next_action: None.
  validation: Owner extracted the existing Conversation `ZoomableImage`/`ImageLightbox` into one dependency-neutral shared component and reused it from Markdown ready images; loading/error, IPC/basePath and blob lifecycle remain unchanged. Image-only Markdown links now yield one accessible lightbox control while ordinary links retain navigation. Fixed reviewer passed three static rounds. Canonical focused tests passed 74/74, Markdown browser regression 1/1 and production build passed. The broader Conversation browser regression fails before image steps at the existing initialization-tools virtual-list `scrollTop` assertion; PM reproduced the identical line-94 failure on unmerged canonical main, proving it is an independent pre-existing regression. Complete Capsule `sha256:0d8488762b85ab0de2a73d3593df7db2f1049f2db981a7a50c1768a12fd37cef` with 293 entries passed signing verification and became `committed_active` through restart `call_6028dcfcfc4243a58118751d0112a104`. Installed self-debug opened the real Conversation design Markdown with 27/27 loaded images, zero loading/failures and 27 zoom triggers. Click opened the correct dialog at 100%, Zoom In reached 125%, Escape closed it, and the local blob URL stayed identical; fresh Enter and Space keyboard opens each produced exactly one correct dialog, backdrop close removed it, and installed console had zero errors/warnings.
  commit: owner `1282877f2 fix: open markdown images in lightbox`; canonical merge `7b27cde45`

- id: conversation-ui-redesign-v2-detailing
  owner: /self/ui_design
  reviewer: PM design-gate acceptance
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: `main` design-only delivery
  task_type: ui_product_design
  depends_on: delivered Conversation v2 design `b5c2f872e`; current installed baseline `sha256:8920113d0f5558574501da93c20b21af84afa766f748ba0fb06d452c67cb49d1`
  files: Conversation v2 spec and dedicated baseline/reference/storyboard assets; product code excluded
  base_commit: `829e1a55d`
  status: redesigning_user_correction
  design_intent: Preserve the existing Workspace tabs shell unchanged while refining Init Context, turn-level disclosure and multi-command/multi-agent activity into an implementable interaction contract grounded in the installed UI and real reference evidence.
  invariants: Workspace tabs remain visible with current navigation semantics in every relevant frame; typed display facts remain authoritative; command and inter-agent semantics stay distinct; active/blocked/approval/error evidence cannot be hidden by folding; RightPanel and existing Terminal/Live Commands relationships are explicit.
  prohibited_paths: No product code; no removal or semantic replacement of Workspace tabs; no universal collapse rule without state exceptions; no generic activity group that erases command/agent identity; no fabricated reference screenshots.
  next_action: UI owner must remove Init Context failure/Retry and Command Retry/Rerun designs, then redraw Command states as an inline collapsible region owned by the surrounding LLM message, with no independent speaker/avatar/card identity. Before regenerating, the owner must actually operate Codex and DSH to capture real tool folded/expanded states, record the operation paths and source/derivation provenance, and map each Command state to its corresponding real reference plus the user-provided folded-tools reference.
  validation: Commit `e24c0af72` supplied four installed baselines and 16 independent full-shell states, and `f5b87f848` added the exact folded-tools reference. User review reopened the design: Init Context and Command must not invent failure Retry/Rerun capabilities that the product does not have, and Command must visually remain inside the LLM message flow rather than appear as a separate speaker/activity card with its own avatar. The accepted direction is the reference's inline disclosure: LLM message content contains a compact command/tool summary that expands and collapses in place. The existing claimed Codex/DSH references are not accepted as evidence because the design delivery did not demonstrate real App operation or provide tool-display references corresponding to the Command folded/expanded states; repository screenshots or generic conversation/output/error images alone do not satisfy the gate.
  commit: format rule `2b47459fc`; four-part redesign `359a25efe`; baseline-grounding rule `fa8693255`; visual redesign `e24c0af72`; final design-gate correction `f5b87f848`

- id: computer-use-post-action-visual-feedback
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `feature/computer-use-post-action-visual`
  task_type: complex_runtime_tool_feature
  depends_on: completed audit `d1e1921ac`; canonical base `d1e1921ac`
  files: Computer Use native Swift action/observation screenshot contract, JS fallback/formatter/schema and focused tests
  base_commit: `d1e1921ac`
  status: installed_effective
  design_intent: Reuse the existing real post-dispatch observation boundary to return one exact target-window crop when visual feedback is explicitly requested or adaptively needed for absent/unusable content AX, allowing a successful act to replace the usual immediate observe without enabling session-wide screenshots.
  invariants: Exact binding, window identity/generation, policy/risk confirmation, typed dispatch/executed facts, independent AX/screen-recording permissions, element-index revalidation, async-state honesty, native/JS contract parity and existing includeScreenshotData compatibility.
  prohibited_paths: No global includeScreenshotData default; no pre-action/pre-dispatch capture for this mode; no default full-desktop image; no fake post-action image for blocked/unsupported/confirmation paths; no screenshot substitution for binding/audit; no broad persistence/state-machine expansion.
  regression_matrix: AX-rich and AX-absent success; blocked/confirmation/unsupported; stale binding/geometry/window switch; independent permissions; element-index; async UI; target-only sensitive desktop; oversized/capture failure; background/closed/recreated target.
  next_action: None.
  validation: `computer.act` now has one non-session `postActionVisual: auto|always|never` parameter, default auto; capture is gated on completed/dispatched post observation, auto requires absent/unusable AX content, and the new path captures one exact target-window crop only. Results preserve execution facts and add bounded phase/identity/geometry/sequence/immediate-stability/capture-or-omission evidence. Reviewer required fixes for sanitization, compact fallbacks, native/JS parity, generation/permissions/visualProof and concurrent observation/action ownership, then returned Pass. Canonical MCP, manager and native-helper suites passed 62/62, 115/115 and 18/18. Complete Capsule `sha256:8920113d0f5558574501da93c20b21af84afa766f748ba0fb06d452c67cb49d1` was built from canonical `15299c84ed`, with 293 manifest entries and deep/strict signed Runtime/helper apps. Restart `call_627e3e8f581f43d6b3b27d65c8bfd115` completed `committed_active`; Launcher externalCurrent, selected, activeLaunch and payloadRegistration agree, phase is running, and Runtime/renderer/app-server processes resolve to the new artifact. Both installed Swift server copies are byte-identical to canonical (`cd004252370cc0794f61c9461d0fd7a15fce2a549f24eba704fe725a0626f0c7`), expose the new enum schema, and installed binaries are arm64. Existing historical degraded supervision evidence remains unrelated and unchanged.
  commit: owner `28b79de69cafba9307137ffe006e530473a73f5d`; canonical merge `15299c84ed`

- id: computer-use-post-action-visual-feedback-audit
  owner: /self/owner_main
  collaborator: /self/ui_design
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: read-only audit
  task_type: runtime_tool_performance_product_audit
  depends_on: installed release `sha256:c3a4bc3144c3e067e9406fa5ce956afe99aeeb826defa3b3e2b456e7714fd678`
  files: Computer Use MCP action/observation/screenshot contract and ui_design tool trajectory; no implementation files authorized
  base_commit: `1a2466725`
  status: audit_complete
  next_action: None until implementation is authorized. If authorized, brief a runtime owner to add a narrow post-dispatch-only, exact-target-window-crop contract; do not merely default the existing session screenshot switch to true.
  validation: Canonical and both installed Swift Computer Use servers are byte-identical (`d9aa5a7524626a46f2edcd303a08de0d207e24a638a9930df0a16971d1bda745`). `computer.act` already performs typed pre/post observations, but `includeScreenshotData` defaults false and, when enabled, applies to pre-action, post-action and element pre-dispatch observations; each may capture full desktop plus target crop even though only the latest images are returned. Success dispatch reaches post-action observe; policy blocked returns pre-action state, and binding/error paths are not image-uniform. The ui_design replay used 10 Computer Use calls (2 inventory, 1 start, 4 observe, 1 bind, 2 act); both acts were blocked and image behavior differed. A successful no-AX action returning one exact-window post-action crop could remove the usual immediate observe and save about 3–5 round trips in that flow, but initial bind/baseline, external UI changes, blocked/missing-image/identity-change recovery, asynchronous stabilization and final proof still require observation. Recommended contract is opt-in or adaptive for absent/unusable content AX, capture only once after real dispatch, never substitute image for exact binding/audit, mark capture phase/sequence/window identity/geometry/executed and typed omission, and avoid default full-desktop disclosure. Minimum regression matrix covers AX rich/absent, success/blocked/confirmation/unsupported, stale binding/geometry/window change, independent AX/screen-recording permissions, element-index revalidation, async UI, sensitive multi-window desktop, oversized/capture failure and background/closed/recreated windows. No code changed.
  commit: `fd41a3052 chore: track computer use feedback audit`; completion `2ccd18073 chore: complete computer use feedback audit`

- id: conversation-ui-redesign-v2
  owner: /self/ui_design
  reviewer: PM design-gate acceptance
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: `main` design-only delivery
  task_type: ui_product_design
  depends_on: canonical `ee55d74a6`
  files: new Conversation v2 design spec and dedicated baseline/reference/storyboard assets; product code and Browser redesign excluded
  base_commit: `ee55d74a6`
  status: design_delivered
  next_action: None until the user requests implementation; any implementation must replay A/B/C/D/E1/E2/F1/F2 in the installed app against this storyboard.
  validation: Dedicated `/self/ui_design` independently delivered a Chinese spec and 15 PNG assets. PM verified the commit contains only the spec and design images, all images exist with valid dimensions, the main design preserves the three-column Morpheus shell, both storyboards share one visual system, and A/B/D/E1/E2/F1 include traceable real reference screenshots. C and F2 visibly state that no real reference UI is available and do not use Claude mechanism images, a Codex draft, or completed states as fake evidence. The spec records derived-to-original provenance, adopt/reject decisions, interaction contracts, implementation acceptance and final ImageGen prompts.
  commit: `b5c2f872e docs: add conversation UI redesign v2`

- id: markdown-image-preview-remount-flicker
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `fix/markdown-image-preview-stability`
  task_type: frontend_user_visible_regression_bugfix
  depends_on: canonical `fb1704b93`
  files: MarkdownContent/MarkdownImage renderer identity and focused mounted-component tests; local image IPC/security contract and unrelated RightPanel behavior excluded
  base_commit: `fb1704b93`
  status: installed_effective
  next_action: None.
  validation: Installed release `sha256:0c13d4f2...` reproduced 90 image additions, 60 removals and 90 `src` changes in 10 seconds, with image count alternating `0 ↔ 30`. The fix moves the stateful image renderer to module scope and passes the resolved base path through the existing context, so unrelated parent renders preserve DOM identity, reads and blob URLs while real target/base-path changes still reload and revoke. Fixed reviewer passed. Owner and canonical browser regression passed 1/1; canonical Markdown/Conversation tests passed 73/73; production build and diff checks passed. Complete Capsule `sha256:c3a4bc3144c3e067e9406fa5ce956afe99aeeb826defa3b3e2b456e7714fd678` became `committed_active` through restart `call_4b773d56122d489c9141c712d8515853`. Installed CDP opened the same 30-image Markdown file with 30 images, zero loading/failures, then observed 10 seconds with 0 additions, 0 removals, 0 src changes and one stable first-image blob URL; console had zero errors/warnings.
  commit: owner `20a9c90f4a9ca0a8fce1fdd0249b845fc7c01ea7`; canonical merge `62cc823e3`

- id: compact-canonical-tools-anchor
  owner: /self/owner_dev_2
  reviewer: /self/owner_dev_2/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-2
  branch: `fix/compact-tools-anchor`
  task_type: complex_frontend_recovery_bugfix
  depends_on: canonical `4aea37b5d`
  files: Conversation/thread Compact projection and focused tests; Markdown/Electron local image paths excluded
  base_commit: `4aea37b5d`
  status: installed_pending_live_acceptance
  next_action: On the next real Compact, inspect the immediate pre-reload live DOM and confirm Summary -> ordinary Init Context -> canonical Initialization Tools, exactly once; then reload and confirm the same order.
  validation: The reopened installed investigation found a live-only gap: a completed Compact marker could retain `startedAtMs` without `completedAtMs`, while a later ordinary Init Context in the same turn already proved recovery completion. Cold reload removed that transient timestamp, so the old acceptance only observed the correct final projection. The follow-up accepts a same-turn post-marker ordinary injected context as typed commit proof, explicitly excluding initializationTools/compactionTools and cross-turn contexts. Fixed reviewer passed. Canonical Conversation/thread/virtualization tests passed 451/451; production build and diff checks passed. Complete Capsule `sha256:c3a4bc3144c3e067e9406fa5ce956afe99aeeb826defa3b3e2b456e7714fd678` became `committed_active` through restart `call_4b773d56122d489c9141c712d8515853`; Launcher selected/current/active/payload identities agree and console has zero errors/warnings. Installed restored DOM is ordered Compact marker, compact summary, ordinary Init Context sections, then exactly one Initialization Tools entry. Immediate live post-Compact installed evidence remains intentionally pending rather than inferred from reload.
  commit: initial owner `38c7df1fa8c3e339f4113d9618c0f952e853e64e`; initial canonical merge `ea0add258`; follow-up owner `3710cd4fca0134eeb779b54118e4a3750b0f08e0`; follow-up canonical merge `fdabadc49`

- id: markdown-local-image-rendering
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `fix/markdown-local-images`
  task_type: electron_frontend_user_visible_bugfix
  depends_on: canonical `4aea37b5d`
  files: Markdown image component/resolver, Conversation cwd plumbing, narrow trusted local raster preview boundary, CSS and focused tests; Compact projection excluded
  base_commit: `4aea37b5d`
  status: installed_effective
  next_action: None.
  validation: A dedicated preload IPC returns only validated PNG/JPEG/WebP/GIF bytes; renderer uses temporary blob URLs. Conversation resolves relative paths from thread cwd and Markdown file previews from the file directory. Extension plus magic bytes, regular-file checks and 20 MiB pre/post-read limits constrain access; SVG, data/javascript URLs, arbitrary renderer file URLs and generic readFile remain unavailable. Reviewer found and owner fixed the RightPanel base directory, stat/read race, onError blob revocation and Windows drive/UNC handling, then passed re-review. Canonical Electron safety tests passed 6/6; combined Compact/Markdown focused suite passed 514/514; RightPanel passed 85/86 with only the known unrelated Browser toolbar CSS source-regex failure; production build and diff checks passed. Installed release `sha256:0c13d4f2a358633297fcabcd63fc811d859b1188c08bdc815aa0881f0b49eb5e` rendered 30/30 project-relative raster images from `docs/superpowers/specs/browser-annotation-interaction.md` through blob URLs with no failures; after renderer reload and reopening the file it again rendered 30/30. The live preload IPC accepted an absolute PNG and returned typed `notFound`, `unsupportedType`, and `unsupportedTarget` failures for a missing PNG, SVG, and data URL. Installed console had zero errors and zero warnings.
  commit: owner `fe5677f77b622f8bb9a381031547d07562311c1e`; canonical merge `8ae4a583eb81280107b9690913c0464dcbc194cf`

### Compact/Markdown installed acceptance

Complete Runtime Capsule `sha256:0c13d4f2a358633297fcabcd63fc811d859b1188c08bdc815aa0881f0b49eb5e` was built from canonical `4a0766e09675887bc88413a4b002c8e17a8d5415`. Its schema-v2 manifest contains 293 entries (166 directories, 113 files and 14 symlinks), target and Runtime/app-server executables are darwin arm64, Electron `app.asar` is present, and the Runtime app plus Computer Use helper passed deep/strict code-sign verification. Restart `call_5cb53f02831547fd92b61ca266718845` completed `committed_active`. Launcher control revision 309840 reports externalCurrent, selected, activeLaunch and payloadRegistration on the new release, externalPrevious retains `sha256:2786f027...`, pendingSelection and lastFailure are null, and active phase is running. Electron renderer and app-server process paths resolve to the new artifact.

- id: code-health-21-composer-submission-ownership
  owner: /self/owner_dev_2
  reviewer: /self/owner_dev_2/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-2
  branch: `cleanup/frontend-composer-boundary`
  task_type: frontend_code_health
  depends_on: canonical `beb0e54a2`
  files: Conversation composer draft-to-payload-to-consume boundary, focused frontend tests; BrowserPanel/page preload/annotation protocol and runtime schema excluded
  base_commit: `beb0e54a2`
  status: installed_effective
  design_intent: Give composer draft construction, immutable submission snapshot and successful prefix consumption a narrower single ownership boundary while preserving all current user-visible and runtime semantics.
  invariants: text/skills/images/browserAnnotations ordering and atomic submission; failure retains the draft; content appended during submission is not consumed; thread, run-config and submission-gate semantics; live/reload display.
  prohibited_paths: no Browser annotation protocol or runtime schema change; no new global state; no cosmetic-only churn; no broad component split without a deleted or narrowed ownership path.
  regression_matrix: empty and mixed drafts; successful consume; failed submission retention; content appended in flight; thread switch.
  next_action: None.
  validation: `App.tsx` now has one local `submitComposerDraftToThread` owner for gate, run-config override, transport and turn application; ordinary composer and Browser annotation retain entry-specific policy. Gate rejection is synchronous and cannot clear the accepted submission's pending/error UI state. ConversationPanel receives one complete `ComposerDraft`; four draft classes preserve appended content during in-flight consumption. Fixed reviewer completed four rounds and returned Pass. Focused frontend tests passed 71/71, production renderer build and diff check passed. No Browser protocol or runtime schema changed.
  commit: owner `5ff047b0d06d088644063b245fe685979022b7d1`; canonical merge `5cfa0c904`

- id: code-health-22-live-history-runtime-boundary
  owner: /self/owner_main
  reviewer: /self/owner_main/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: `main`
  task_type: backend_code_health
  depends_on: canonical `cce76ba61`
  files: thread-service live history API and app-server rollback/client-recovery callers
  base_commit: `cce76ba61`
  status: installed_effective
  design_intent: Loaded/running rollback and recovery read one provider-neutral live/config/display snapshot boundary; cold persisted history remains authoritative only for unloaded threads.
  invariants: rollback response and lifecycle ordering; client recovery identity/source validation; native/external provider neutrality; cold restore authority.
  prohibited_paths: no replacement broad registry/facade; no schema or persisted-state expansion; no live/persisted merge fallback.
  regression_matrix: authoritative live rollback; rollback integration and resume persistence; client recovery success/conflict/host failure; thread-service runtime tests.
  next_action: None.
  validation: Deleted `LiveThreadHistoryRuntime::read_live_thread` and its native/external implementations. Rollback now combines `LiveThreadSnapshot` and `LiveThreadDisplaySnapshot` through the existing projector and clears stale completed/wait flags before snapshotting; recovery reads presentation/config facts. Fixed reviewer passed. Four focused suites and debug app-server build passed; diff check passed. Full-repo fmt check remains blocked by pre-existing broad formatting drift and was not applied.
  commit: canonical `ffacd17839025d688b94af0766f96fd6b5304e0e`

- id: code-health-23-git-panel-parsing-boundary
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `cleanup/git-panel-parsing-boundary`
  task_type: electron_code_health
  depends_on: canonical `beb0e54a2`
  files: Electron Git panel command projection/parsing and focused tests
  base_commit: `beb0e54a2`
  status: installed_effective
  design_intent: Keep Git process I/O and read orchestration in `gitPanel.cjs`, while one pure module uniquely owns builders, parsing, normalization and language mapping.
  invariants: command arguments/order, error mapping, output shape/order, porcelain rename/copy, binary/large guards, paths/languages and CommonJS import contract.
  prohibited_paths: no frontend Git UI, Browser, app-server/thread-service or multiple parsing layers; no duplicate implementations.
  regression_matrix: graph connectors; porcelain rename/copy; refs; commit status; path/language; real diff/rename/binary handling.
  next_action: None.
  validation: `gitPanel.cjs` shrank 839 to 545 lines and delegates/re-exports one 316-line pure `gitPanelParsing.cjs`; no double implementation remains. Fixed reviewer passed. Git panel tests passed 24/24 and renderer production build/diff check passed. Full `pnpm test` has three reproducible pre-existing source-regex failures in Browser navigation/package-mac files not touched by this tranche.
  commit: owner `6a5aaf08d54cf1360ea26013ef9c7cce2bba3f5c`; canonical merge `cc0ff7b4c`

- id: code-health-24-terminal-replay-boundary
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `cleanup/terminal-replay-boundary`
  task_type: electron_code_health
  depends_on: canonical `af14c255b`
  files: Electron Terminal bounded replay, sequence and command-output cache plus focused tests
  base_commit: `af14c255b`
  status: installed_effective
  next_action: None.
  validation: One new pure `terminalReplay.cjs` uniquely owns the 1 MiB byte budget, safe truncation, sequence duplicate/gap handling and command-output cache lifecycle. `terminalPanel.cjs` retains orchestration and shrank 909 to 694 lines. Reviewer found one residual cap decision; owner moved it behind `createTerminalReplayState`, added an ownership assertion, and follow-up review passed. Terminal tests passed 56/56, renderer build and diff check passed. Full `pnpm test` reproduced only the three known unrelated Browser/package source-regex failures.
  commit: owner `5fc5b5aba6b478e8af0063ea2b9362277a6d7cb1`; canonical merge `c3c646061`

- id: code-health-25-renderer-model-catalog-owner
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `cleanup/renderer-model-catalog-owner`
  task_type: frontend_code_health
  depends_on: canonical `af14c255b`
  files: App model catalog ownership, NewThread and RunConfigPicker consumers, focused tests
  base_commit: `af14c255b`
  status: installed_effective
  next_action: None.
  validation: App is the sole renderer owner of model catalog I/O, normalization, loading and error state; NewThread and RunConfigPicker consume ordinary props and retain only local selection/fallback derivation. Production `src` has one `listModels()` call instead of three. Fixed reviewer completed three rounds and passed after stale retry expectations and loading-edge protection were corrected. Focused tests passed 79/79, renderer build and diff check passed.
  commit: owner `a5b74443a17ec61a2357b205262b9fb9116cafa7`; canonical merge `9cd3ed9dc`

- id: code-health-26-feedback-rollout-path-boundary
  owner: /self/owner_dev_2
  reviewer: /self/owner_dev_2/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-2
  branch: `cleanup/feedback-rollout-path-boundary`
  task_type: backend_code_health
  depends_on: canonical `af14c255b`
  files: feedback processor and feedback-specific live rollout-path copied read
  base_commit: `af14c255b`
  status: installed_effective
  next_action: None.
  validation: FeedbackRequestProcessor no longer depends on broad `LiveThreadInspectionRuntime`; `LiveThreadFeedbackRuntime` exposes one live-only copied rollout path for native/external threads while app-server retains live-first/cold-StateDb fallback policy. Fixed reviewer passed. Thread-service and app-server focused tests, targeted rustfmt, debug app-server build and diff check passed.
  commit: owner `3aa315f2c663e261c15737783bcf9d4a1a15ed6f`; canonical merge `86a0b33a7`

### Code-health batch installed acceptance

Complete Runtime Capsule `sha256:b80816020b40ec4bfddee52dcae2b4b5a317498bb5cb72e6ef957a62bbe8b31a` was built from canonical `bafe67e8a077874df369a151068fd237c0d58214`. Schema v2 and all 293 manifest entries were recomputed; target and runtime/app-server/helper binaries are darwin arm64; Electron main, preload and renderer are present in app.asar; default config is included; runtime and Computer Use helper passed deep/strict code-sign verification. Restart `call_283f7ee92b7b4a9fb87a838d57164e49` completed `committed_active`. Control revision 307369 reports externalCurrent, selected, activeLaunch and payloadRegistration on the new release, externalPrevious retains `sha256:45bbc383...`, pendingSelection is null and phase is running. Process paths for Electron, renderer and app-server resolve to the new artifact. Installed CDP smoke attached to port 9223, confirmed Electron 37.10.3 and the new artifact URL, rendered Projects/Conversation/Right Panel/Terminal surfaces, and reported zero console errors or warnings.

- id: code-health-27-lsp-file-target-boundary
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `cleanup/lsp-file-target-boundary`
  task_type: electron_code_health
  depends_on: canonical `65eda6c40`
  files: Electron LSP file-target DTO/cache-key/projections and manager tests
  base_commit: `65eda6c40`
  status: installed_effective
  next_action: None.
  validation: One pure `fileTarget.cjs` uniquely owns the DTO, cache key and describe/status/definition projections; manager retains adapter/root/command/client orchestration and shrank 316 to 222 lines. Fixed reviewer passed. LSP tests passed 15/15, renderer build and diff check passed; full test reproduced only three known unrelated source-regex failures.
  commit: owner `bae311cbd8cb5ccf81b8c21e0d18bae3a17f4004`; canonical merge `5160ef038`

- id: code-health-28-right-panel-pure-projection-cache
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `perf/right-panel-view-model-cache`
  task_type: frontend_performance
  depends_on: canonical `65eda6c40`
  files: RightPanel pure todo/workflow projections and focused tests
  base_commit: `65eda6c40`
  status: installed_effective
  next_action: None.
  validation: Todo status aggregation changed from four array traversals to one and is memoized by todoItems; workflow projection is memoized by thread/availableWorkflows. Reviewer caught hidden Date/time inputs in thread analysis, so that memo was fully removed and old refresh semantics preserved. Fixed reviewer passed after four rounds. New gate passed, thread-analysis/workflow tests passed 42/42, renderer build and diff check passed; one RightPanel Browser CSS assertion was confirmed already stale at the base.
  commit: owner `cd9da4288c3dfa4158f2fe39f5d29fa747960be9`; canonical merge `02be65c54`

- id: code-health-29-persisted-thread-metadata-runtime
  owner: /self/owner_dev_2
  reviewer: /self/owner_dev_2/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-2
  branch: `cleanup/persisted-thread-metadata-runtime`
  task_type: backend_code_health
  depends_on: canonical `65eda6c40`
  files: thread-service-api persisted metadata write and app-server callers
  base_commit: `65eda6c40`
  status: installed_effective
  next_action: None.
  validation: A single-method provider-neutral `PersistedThreadMetadataRuntime` now owns persisted metadata writes; the app-server-local forwarding facade and re-export were deleted. Name and memory-mode focused tests passed; metadata update passed 7/8, with the remaining ephemeral case failing during pre-request thread/start setup and never entering this path. Debug app-server build, targeted rustfmt, residual-symbol and diff checks passed. Fixed reviewer passed.
  commit: owner `939198011ffd803d19076f2fc99bc9d503fea8d8`; canonical merge `7dccdcdf3`

- id: code-health-30-workspace-tab-commit-owner
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `cleanup/workspace-tab-commit-owner`
  task_type: frontend_code_health
  depends_on: canonical `594647d8b`
  files: App workspace-tab state/ref/persisted-order commit and focused gates
  base_commit: `594647d8b`
  status: installed_effective
  next_action: None.
  validation: One App-local helper now uniquely commits workspaceTabsRef, React state and persisted order; eight callers retain their own next-tab, remap/filter, active-id and fallback policy. Production code net deleted 35 lines and ownership entry points fell from eight to one. Fixed reviewer passed. Workspace tests passed 11/11, focused RightPanel ownership tests passed 13/13, renderer build and diff check passed.
  commit: owner `664cd8147`; canonical merge `88169b005`

- id: code-health-31-app-server-home-defaults-boundary
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `cleanup/app-server-home-defaults-boundary`
  task_type: electron_code_health
  depends_on: canonical `594647d8b`
  files: Electron AppServerClient MORPHEUS_HOME defaults/seed I/O and tests
  base_commit: `594647d8b`
  status: installed_effective
  next_action: None.
  validation: One `homeDefaults.cjs` uniquely owns default materialization, config/Compact seed selection and controlled fs I/O; appServerClient retains lifecycle/orchestration and shrank 1285 to 1159 lines. Start order and CommonJS exports remain stable. Fixed reviewer passed. AppServerClient tests passed 61/61, renderer build and diff check passed; full test reproduced only three known unrelated source-regex failures.
  commit: owner `2489beb9389fcbc8b5775df0159d59a3499f3073`; canonical merge `13226717c`

- id: code-health-32-live-usage-replay-wrapper
  owner: /self/owner_dev_2
  reviewer: /self/owner_dev_2/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-2
  branch: `cleanup/live-usage-replay-wrapper`
  task_type: backend_code_health
  depends_on: canonical `594647d8b`
  files: app-server usage replay helper and four production callers
  base_commit: `594647d8b`
  status: installed_effective
  next_action: None.
  validation: Deleted the app-server-local `ThreadUsageSource` trait, bound wrapper struct/impl and four constructions. Replay and event callers now directly use existing `LiveThreadUsageRuntime`; one stateless helper retains warn/default behavior. Fixed reviewer passed. Replay modes, ThreadId forwarding, resume/compaction usage tests and debug app-server build passed; two broad integration failures occurred before or outside this helper path and were not used as success evidence.
  commit: owner `4e35adba1e69b41f39b2aaf75fd2a596d1801ccc`; canonical merge `23ae58bb7`

### Second code-health batch installed acceptance

Complete Runtime Capsule `sha256:98b14c9ccb9ec03ba3bea4af07b8bc6ce118fdfc882b22dd3ab0b165c3a99a74` was built from canonical `8a11d359978638c1c3b6db08ccce56b11737957b`. Schema v2 and 293 entries were recomputed; Electron main/preload/renderer, release app-server, default config and signed helper were verified as darwin arm64; runtime and helper passed deep/strict code-sign checks. Restart `call_a20038355d9443f7b016099652013c9d` completed `committed_active`. Control revision 308999 reports externalCurrent, selected, activeLaunch and payloadRegistration on the new release, externalPrevious retains `sha256:b8081602...`, pendingSelection is null and phase is running. Electron and app-server process paths resolve to the new artifact. Installed CDP smoke attached to port 9223, confirmed Electron 37.10.3 and the new artifact URL, rendered the restored project/conversation/right-panel shell and reported zero console errors or warnings.

- id: code-health-33-settings-config-state-applier
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `cleanup/settings-config-state-applier`
  task_type: frontend_code_health
  depends_on: canonical `bad1d994a`
  files: SettingsPanel config snapshot state application and focused tests
  base_commit: `bad1d994a`
  status: installed_effective
  next_action: None.
  validation: A component-local applier uniquely owns seven config snapshot setters; load/save retain I/O, cancellation, status/error/notice and path/version fallback policy. Fourteen duplicated setter sites became seven. Fixed reviewer passed. Settings/config tests passed 28/28, renderer build and diff check passed.
  commit: owner `dd52eead8`; canonical merge `e4fc24e18`

- id: code-health-34-electron-dead-helpers
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `cleanup/electron-dead-helpers`
  task_type: electron_code_health
  depends_on: canonical `bad1d994a`
  files: unreachable private self-project/workspace helpers only
  base_commit: `bad1d994a`
  status: installed_effective
  next_action: None.
  validation: Deleted six non-exported, repo-unreferenced helpers and 42 lines without changing any export or live workspace/self/AppServer path. Fixed reviewer passed. Focused tests passed 83/83, renderer build, residual-symbol and diff checks passed; full test reproduced only three known unrelated source-regex failures.
  commit: owner `17f2674d311f4de0fc5cadb406ebe6604af244cd`; canonical merge `c57184709`

- id: code-health-35-native-thread-steer-runtime
  owner: /self/owner_dev_2
  reviewer: /self/owner_dev_2/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-2
  branch: `cleanup/native-thread-steer-runtime`
  task_type: backend_code_health
  depends_on: canonical `bad1d994a`
  files: app-server steer adapter and TurnRequestProcessor wiring
  base_commit: `bad1d994a`
  status: installed_effective
  next_action: None.
  validation: Deleted the 44-line `AppServerLiveThreadSteerRuntime` trait/blanket adapter; TurnRequestProcessor now directly depends on existing native-only `NativeThreadSteerRuntime`. External-root gate ordering and all steer/analytics mappings remain. Fixed reviewer passed. Focused steer, client metadata, status and external-root tests, debug app-server build, targeted rustfmt, residual-symbol and diff checks passed.
  commit: owner `8a1bc7f961821628d1418ea5792cb8a915468f24`; canonical merge `4a389cbd2`

### Final code-health batch installed acceptance

Complete Runtime Capsule `sha256:2786f027b47ef671f15aaf6a2592d7adb834cfd4e900848a99ac4ef586c5a2e8` was built from canonical `ec8ce1d673cf708238e8aa4ff45586f3dff4269f`. Its manifest has schema v2 and 293 entries (166 directories, 113 files and 14 symlinks), source commit `ec8ce1d673cf708238e8aa4ff45586f3dff4269f`, SHA-256 `1c23c1373cb8dc30da8e3a90a350f5b55a02f30ed74711c714e86530b7457158`, and the app passed deep/strict code-sign verification. Restart `call_26ce32ce176741f9887a5f2e1079c880` completed `committed_active`. Control revision 309328 reports externalCurrent, selected, activeLaunch and payloadRegistration on the final release, externalPrevious retains `sha256:98b14c9c...`, phase is running and no pending selection exists. Electron, renderer and app-server process paths resolve to the final artifact. Installed self-debug attached to CDP port 9223, confirmed the exact artifact URL and Electron 37.10.3, rendered the `/self` project/goal shell, and reported zero console errors or warnings.

- id: computer-use-cursor-latency
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `perf/computer-use-cursor-latency`
  task_type: complex_runtime_ui_performance_bugfix
  depends_on: canonical `41d26c0b606bd808eef46904409b0221ccb3f6fc`
  files: Computer Use target-bound/global input dispatch, persistent virtual cursor publication/overlay, action timing and related focused tests; Browser Annotation excluded
  base_commit: `41d26c0b606bd808eef46904409b0221ccb3f6fc`
  status: installed_effective_pending_real_target_interaction
  design_intent: When Computer Use deliberately falls back to system/global mouse or keyboard input for an exact bound target, its visible virtual cursor and action feedback must remain truthful and synchronized with the real dispatched pointer/action. Reduce avoidable per-action latency without weakening exact-window targeting, permission gates, policy evidence, audit output or post-action verification.
  problem_model: During official Codex interaction, global `CGEvent` clicks and `System Events` keystrokes moved/used the system pointer but did not move the Computer Use virtual cursor; Computer Use observe/action round trips also felt slow. Likely hotspots include a split between target-bound overlay publication and foreground/global fallback dispatch, plus serial preflight/observe/screenshot/AX work. Owner must measure before changing behavior and locate the actual critical path.
  invariants: exact-window binding and generation checks; no target activation/raise by overlay publication; persistent overlay remains click-through and WindowServer-occluded; system pointer is never moved merely to animate the virtual cursor; a claimed click/keypress requires real dispatch evidence; safety/permission checks and typed audit facts remain intact; action result must not claim virtual-cursor movement when unavailable.
  prohibited_paths: no fake success or animation-only cursor; no blanket use of global input in place of target-bound Accessibility; no disabling screenshots/AX/policy checks without evidence they are redundant for that action; no app-name/tool-name special cases; no global topmost overlay; no speculative new persisted state machine.
  regression_matrix: target-bound AX click/text; foreground global mouse fallback; foreground keyboard fallback; unsupported key; background/occluded target; stale binding/window generation; click with screenshot requested or omitted; repeated actions; permission denied; virtual cursor position/action label before and after dispatch; latency benchmark with warm and cold calls.
  next_action: PM verifies installed keyboard fallback cursor/action-label synchronization and AX action latency against a real target app with GUI/Accessibility permission context.
  validation: Fixed reviewer completed three rounds and returned Pass. Dev focused tests passed: Swift helper 17/17, Computer Use manager 112/112, MCP 60/60; Swift debug helper build and permission probe passed; `git diff --check` passed. Same-machine 12-sample benchmark: action warm median 799.37ms -> 570.46ms (-228.91ms, -28.6%), p95 1342.47ms -> 613.63ms; observe remained effectively unchanged. Implementation reuses one narrow actionFact for keyboard fallback overlay and dispatch proof, keeps `systemCursorMoved:false`, removes only the fixed 180ms CSS-animation wait, and adds no global pointer fallback or weakened policy/binding check. Complete Capsule `sha256:20e9780ddd18b34bdb15b72ace410544778df1402b94941d826e7118ce50515b` from canonical `77649c1ea891c825ffc4abfb115705dfb11ce8c4` passed schema-v2/293-entry, darwin arm64, Electron entrypoint, app-server/default-config and deep/strict signature gates. Restart `call_993754f263d042ddb90874e601f4309f` completed `committed_active`; control revision 303584 reports externalCurrent/selected/activeLaunch/payloadRegistration on the same release, pendingSelection null and phase running. Renderer CDP and app-server PID/path both resolve to the new artifact; externalPrevious remains intact.
  commit: owner `4e59b203415e5eb02cffb6961a95080918bb17cd`; canonical merge `c017f5180eb7c086f5327f4c87822c0d4f3690e2`

- id: conversation-ui-interaction-redesign
  owner: /self
  reviewer: /self/owner_dev_2/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-2
  branch: pending `ui/conversation-redesign`
  task_type: full_conversation_product_ui_redesign
  depends_on: canonical `a192090b9ccb91c9bb9eb967fc60479124f098ac`
  files: Conversation timeline/projection/presentation, composer and interaction state, related focused tests and styles; Browser and browser-annotation surfaces excluded
  base_commit: `a192090b9ccb91c9bb9eb967fc60479124f098ac`
  status: design_anchor_created
  design_intent: Redesign the complete Conversation surface as Morpheus's primary operational workspace: make user intent, assistant reasoning/output, tool and agent activity, streaming/waiting/blocked state, Compact boundaries, errors/recovery, attachments and composer controls easier to scan and operate without hiding typed audit facts or changing runtime semantics.
  interaction_contract: The redesign must define entry and focus, reading and navigation, streaming feedback, tool/agent activity disclosure, message selection/copy, composer modes and attachments, send/cancel/stop/takeover/retry, errors and recovery, completion proof, reload/restored/stale behavior, keyboard and narrow-width behavior. Browser is not part of this task.
  discovery: Capture the current installed Morpheus Conversation via self-debug/frontend-debug/playwright-cli. Compare the local DSH reference source and shipped Codex UI, clearly separating source observations, shipped static Evidence, runtime observations, inference and unknowns. Produce a ranked pattern matrix and adapt only semantics Morpheus can truthfully support.
  invariants: typed EventMsg -> ThreadItem display; complete provider-visible inputs and outputs remain visible and reloadable; persisted audit facts are not rewritten; live/reload parity; current thread/agent/tool/Compact semantics remain intact; simple clear UI with the existing shell and adjacent panels preserved unless evidence justifies a bounded change.
  prohibited_paths: no Browser coupling; no marketing/chatbot aesthetic; no fake runtime states; no raw marker or assistant-envelope parsing; no hiding tool failures or model input; no speculative backend/schema/state-machine expansion for visual convenience; no implementation before baseline, product contract, comparative matrix and contextual design anchor are reviewed.
  next_action: PM reviews the generated anchor against the baseline and evidence, completes the reference matrix, ranked backlog, interaction contract and executable design brief, then obtains user acceptance before assigning implementation.
  validation: Installed Morpheus baseline captured at 1728x1085 under `/tmp/morpheus-conversation-redesign/` with real user/assistant/tool/inter-agent/Compact/composer/running states; blocked/error/restored remain static-fixture-only. DSH source `0.2.1-rc.2-687f282` built successfully with 9/9 build gates and runs locally at 127.0.0.1:3080; Playwright opened a real long conversation with 23 turn anchors, Conversation/Trace tabs, per-turn completion state/duration, subagent activity, copy/feedback/branch/usage actions and composer controls, with zero console errors/warnings. Runtime evidence: `dsh-initial.png/yaml` and `dsh-session.png/yaml` in the same temp directory. Codex runtime reference is `/tmp/morpheus-conversation-redesign/codex-runtime-reference.png`; shipped ASAR static analysis remains partial Evidence `ev_95c32d2475c88f758e5148a881c2b44e46d19cc8e64a5dfbc0b12f2744eb0fc9`. One contextual design anchor was generated at `generated_images/01a08b3c-f5de-7ae3-99e3-b72f4f0a6c7b/call_c49b1330e4554cfa8f7e458197534ee4.png`.
  commit: pending

- id: browser-annotation-related-thread
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: pending owner branch
  task_type: complex_cross_layer_browser_feature
  depends_on: canonical `a192090b9ccb91c9bb9eb967fc60479124f098ac`
  files: Electron Browser navigation/session/preload and security; BrowserPanel/RightPanel UI and tests; narrow typed thread annotation delivery path if existing message input cannot truthfully carry the annotation
  base_commit: `a192090b9ccb91c9bb9eb967fc60479124f098ac`
  status: installed_effective
  design_intent: Current delivery is limited to a truthful Annotate toggle, real WebContentsView hover/select/reselect, anchored inline comment editing and complete cleanup/error behavior. Official Codex's Browser-linked composer remains documented as a later product direction, but the user explicitly deferred its implementation; do not add linked chat, thread selector, comment chips or new chat state in this slice.
  interaction_contract: Link activation routes eligible http/https targets to Browser with an explicit modifier/command external-open escape hatch. Annotation mode is visible and cancellable. Selection/highlight/scroll/DOM mutation stay inside the fixed trusted page preload; only confirmed bounded semantic comments cross IPC. The anchored editor confirms a comment into a removable chip in the Browser-associated chat box without sending. The linked chat header displays its bound thread and requires reconfirmation on target change. Its single Send combines overall text and all browser comments into one typed submission and produces reloadable Conversation audit evidence. Browser Context is bound to the active browser tab and shows only active tab, draft/comment count, related-thread lifecycle, latest delivery and limited recent activity; it never duplicates the full transcript. Errors, stale anchors, unavailable preload, send failure and permission denial remain visible and retryable.
  invariants: WebContentsView remains main-owned; page JavaScript receives no Node or generic IPC access; annotation preload is fixed and trusted; no high-frequency mouse/scroll/mutation IPC; durable/provider-visible input must match what is shown; browser tab/thread binding is explicit; existing Browser navigation/tab/background retention and main Conversation behavior remain intact.
  prohibited_paths: no switch to Electron webview; no raw DOM/HTML dump as model input; no arbitrary renderer-selected preload path; no fake overlay conversation disconnected from thread runtime; no sending drafts before explicit confirmation; no default system-browser open for eligible ordinary links; no blanket permission allow in the new annotation bridge.
  regression_matrix: eligible/internal versus modifier/external link opening; annotation enter/cancel/select/reselect/confirm; dynamic DOM, scroll and reload anchor behavior; unavailable/stale selection; send success/failure/retry; destination thread switch; overlay expanded/collapsed/restored; live/reload thread message parity; tab switch/close/background; popup/navigation security; long content and narrow right panel.
  design_baseline: current installed Morpheus renderer captured through CDP on 2026-10-22 at `docs/superpowers/specs/assets/browser-annotation/morpheus-installed-baseline-2026-10-22.png`; preserve the three-column shell, central Conversation, right-panel rail, existing Browser tabs/address bar and compact density.
  design_mockup: baseline-derived Selecting, Editing and Browser-linked-chat states are `docs/superpowers/specs/assets/browser-annotation/morpheus-expected-selecting.png`, `morpheus-expected-editing.png` and `morpheus-browser-linked-chat.png`. They supersede all earlier detached mockups and preserve the installed Morpheus shell while adding active toggle, Browser Context status, outline/marker, anchored editor and a compact linked composer inside Browser.
  codex_reference: real official Codex runtime interaction was executed on 2026-10-22 and captured as `docs/superpowers/specs/assets/browser-annotation/codex-annotation-{hover,selected,comment-entry,comment-added,escape-cleanup}.png` plus `codex-browser-linked-chat.png`. It verifies active toggle, real guest-page hover, locked selection, anchored comment entry, confirmation, Esc cleanup, and a floating Browser chat box explicitly bound to the current conversation. Shipped artifact static evidence shows structured `browser_annotations` and `# Browser comments:` in submitted model context. The Codex workspace shell is not a Morpheus layout target.
  next_action: None.
  validation: Scope audit accepted. It found revised Browser Context UI coexisting with stale `onSendRelatedThreadMessage`/full-recent-message wiring and an incomplete send path. The minimal Rust `UserInput::BrowserAnnotation` variant is retained because plain text would lose typed reload identity, a separate artifact would create non-atomic duplicate facts, and extending TextElement would still require schema change while weakening semantics. Final implementation spans 50 files but stays within the three necessary cross-layer boundaries: main/preload annotation security and generation state; per-thread composer/submission integration; one structured input projected to native/external provider text plus live/reload typed audit. It adds no database, parallel history, annotation service or generic IPC. Fixed reviewer completed four rounds plus incremental re-review and returned Pass. Electron tests passed 15/15; frontend focused tests 245/245; focused model-input, app-server-protocol, external provider live/restart/cold-read, thread-service tests passed; renderer production build, app-server production build, targeted formatting and diff check passed. Complete Capsule `sha256:eff886dbeb0a9d1049e681f1f81d26652b04ea07e3b15b10547bcf5b15d37c93` from canonical `daf195325d699e4f436bc75e6b2a98c449fc5ff1` passed schema-v2/293-entry, arm64 app-server and deep/strict signature checks; restart `call_b687d9ef54024e859e51c35e748b0041` completed `committed_active`. Installed self-debug then found a blocker: after a real Browser tab loaded `http://127.0.0.1:8765`, clicking Annotate entered active UI but produced `Error invoking remote method 'codex:browser:annotation': Error: No handler registered for 'codex:browser:annotation'`. Renderer console remained 0 errors/warnings because the failure was caught and displayed. Follow-up commit `b7d1b9f14` fixes exact channel parsing, implements truthful pending/on/off toggle, real WebContentsView hover/select/reselect and bounded anchored editor, and closes disable/Esc/Cancel/reload/tab-switch/unmount/stale/error cleanup using request identity, exact generation matching and an eight-event bounded early buffer. Browser-linked chat remains deferred. Fixed reviewer completed six rounds and returned Pass. Follow-up Electron tests passed 12/12, renderer annotation tests 7/7, production renderer build and diff check passed. Design-fidelity rework owner commit `8735bfaac` removes Browser Context entirely, keeps a compact real-thread label, makes the page-anchored popup the only editor with Cancel/Add to prompt/Send now, reuses the existing composer/submission gate, preserves retryable failure state and cleanup, and adds no new protocol or persistence. Fixed reviewer returned Pass; Electron tests passed 12/12, BrowserPanel tests 8/8, scoped formatting, renderer production build and diff check passed. Canonical merge is `e35b72463`.
  installed_acceptance: Complete Capsule `sha256:d6c327884468f5def4ffb17e139424980f3e48c8a4849a264c098d95160bd8a1` from canonical `a71bf65e277944cca724e841b5848b8e5fca86e3` passed schema-v2/293-entry, arm64 payload, default-config and deep/strict signature gates. Restart `call_d591d5fc3091444c9de8ca1ec032eb3f` completed `committed_active`; current release identities agree, pendingSelection is null and phase is running. Real WebContentsView acceptance proved hover/select, dynamic element selection, Esc cleanup and absence of handler/console errors, but found a design blocker: confirming the anchored page popup opens a second editable `Browser comment editor` in Browser Context. The authoritative design has one page-anchored popup editor; Browser Context must not become a duplicate editing surface, and linked chat remains deferred. Design-fidelity delivery rebuilt a complete schema-v2/293-entry Capsule from canonical `0588f7466` with release `sha256:45bbc383bb78eaa09232ca588d2737dc2eba7a13754cc4efd0d41e9f78635eb1`; activation `capsule-1792662247041-68b7dfa5d2ec69ad` completed via restart `call_725c951603b84237807f130a6a85f809` as `committed_active`. Control revision 304187 reports externalCurrent, selected, activeLaunch and payloadRegistration on the same release, pendingSelection null and phase running; renderer and app-server paths/PIDs resolve to the new artifact. Installed acceptance on a real WebContentsView page proved the compact `Thread: /self` label, no separate Browser Context surface, selecting state, one locked selection, the single anchored popup with Cancel/Add to prompt/Send now, Add-to-prompt producing one removable structured composer chip without sending, toggle-off plus reload cleanup, and zero renderer console errors/warnings. Send-now exactly-once/failure-retry remains covered by the focused BrowserPanel/Electron regression tests rather than sending a synthetic annotation into the active PM thread.
  commit: initial owner `fbe5a01aa6238eb4ac4c1b4edac70f7ba56e6848`; initial canonical merge `15ecd34e86fd3a81eae4e9c785a3bb0ddbe3217d`; follow-up owner `b7d1b9f14d74a37ddcce780cc7432cfe173622d4`; follow-up canonical merge `d4bb52a18`; design-fidelity owner `8735bfaac`; canonical merge `e35b72463`

- id: right-panel-max-width-increase
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `ui/right-panel-max-width`
  task_type: low_risk_frontend_ui_adjustment
  depends_on: canonical `2f3f1ecba8c7697dc8311badb19467104a115faa`
  files: right-panel resize bound and focused layout tests only
  base_commit: `2f3f1ecba8c7697dc8311badb19467104a115faa`
  status: installed_effective
  design_intent: Let users drag the right panel modestly wider on desktop while preserving the conversation workspace, existing default width, collapse behavior, and responsive constraints.
  next_action: None.
  validation: Installed baseline at a 1728px viewport was exactly 795px, matching the old 0.46 cap. Owner changed only the max contract to 0.50, preserved the 0.31 default and all left/min/collapse wiring, added odd-width rounding and resize reclamp coverage, passed 4/4 focused tests, production renderer build and diff check, and obtained fixed-reviewer Pass. Complete Capsule `sha256:3bf5174c6e4de3783baa3ee7fec64d1e12f5f65318874ec23884b509d31d4ffa` installed the change; installed self-debug at a 1520px viewport dragged the panel to exactly 760px, matching the new 0.50 cap.
  commit: owner `a5be8c2cadd1205856fc7ef03aff1cf389439676`; canonical merge `82520d6f69f67ef157e9426c8a51b4d5fdc3c933`

- id: compact-live-summary-stable-order
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `compact-stream-order-fix`
  task_type: complex_frontend_runtime_bugfix
  depends_on: canonical `2f3f1ecba8c7697dc8311badb19467104a115faa`
  files: typed Compact event emission/retraction only if evidence requires it; root-worker live thread reducer/projection, Conversation keys/grouping, focused tests
  base_commit: `2f3f1ecba8c7697dc8311badb19467104a115faa`
  status: installed_effective
  design_intent: From the first typed Compact lifecycle event, reserve the summary's final causal position and update the same typed item in place; successful completion must not visually jump, duplicate, or rebuild unrelated conversation content.
  problem_model: Installed-state reproduction shows a tool item temporarily above the streaming summary, while completed state self-corrects. Persisted/final ordering is therefore probably authoritative; the likely defect is provisional live insertion/identity/anchor or hydration timing. Existing audit also found destructive marker-time client truncation and incomplete backend retraction on failure, which must be evaluated as related invariants rather than assumed root cause.
  invariants: typed `EventMsg -> ThreadItem` display path; tool call/output transaction atomicity; stable summary identity/key across start/delta/complete; no rewrite of durable audit history; live completion and reload order agree; failed/cancelled Compact restores the previous projection if provisional boundaries were emitted.
  prohibited_paths: no CSS order; no tool-name/UI-text/raw-marker/assistant-envelope special cases; no persisted-history rewrite; no per-delta whole-conversation rebuild; no speculative schema/state machine where existing typed ids/order facts suffice.
  next_action: None.
  validation: The first fix created stable `<marker-id>:summary` at marker start, repaired it idempotently for snapshot/start races, and retracted it with the marker; fixed reviewer passed, focused tests passed 437/437, and the production renderer build passed. Complete Capsule `sha256:3bf5174c6e4de3783baa3ee7fec64d1e12f5f65318874ec23884b509d31d4ffa` from canonical `14652f17c0e6aef3c5acb260fdb285c5d8c797c5` was built, activated by restart `call_3134429d5ba64d9594bbd1cb10d1bb7f`, and remained running with no Launcher error. Installed validation then failed on a real checkpoint Compact: rollout `compact-000252.jsonl` contains a completed `InjectedContext(kind=compactionTools)` followed by completed `ContextCompaction` id `0a000970-94b2-4451-8f7d-6df92b4d6aaa` with the full summary, then `context_compacted` and new Init Context; the installed conversation DOM shows Compact-time Tools and the new Init Context but no Compact summary article, with zero console errors/warnings. The follow-up accepts only a typed `item/completed ContextCompaction` with a non-empty summary and completion timestamp that is strictly newer than the latest committed Compact boundary; duplicate id, empty summary, missing timestamp, and old/equal/unknown boundaries remain rejected. It creates the existing marker/summary pair, preserves stable ids and ordering through subsequent Init Context projection and reload, and adds duplicate replay idempotence coverage. Owner tests passed 438/438, production renderer build and diff check passed; the fixed reviewer returned final Pass. Complete Capsule `sha256:c2eff69042c7585c060a3eaa9bab8cf461e729b9cfcbff366d64cb4d1d95e55e` from canonical `a192090b9ccb91c9bb9eb967fc60479124f098ac` passed schema-v2/293-entry, arm64 app-server and deep strict signature checks, then restart `call_912e67b5cb1445bcbeb8f7f48b823806` completed `committed_active`. Installed manual Compact on idle `/telebot` advanced compactions 23→24 and emitted completed item `69e8be04-27bc-4e87-bbba-a14c08dbc7e3` with a 6,099-character summary. Live `thread/read` contained exactly one marker and one `<id>:summary`, followed by the new Init Context; the installed DOM rendered summary first, then Init Context sections, then the stable Compact-time Tools audit item. Reload preserved the same order and exactly-one summary. Console and alert counts were zero. All three idle dev checkouts were fast-forwarded to canonical `a192090b9`.
  commit: initial owner `e6a67c20c0600ae683e1f6922d069be3457184a2`; initial canonical merge `14652f17c0e6aef3c5acb260fdb285c5d8c797c5`; follow-up owner `6392b64aef34a7169fe04365761fc21903f664ba`; follow-up canonical merge `a192090b9ccb91c9bb9eb967fc60479124f098ac`

- id: code-health-20-tranches
  owner: /self
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: `main`
  task_type: performance_and_code_health_program
  depends_on: canonical `40cca210e080aa46a89709347bb731611fe9d731`
  files: selected per tranche; no overlapping checkout ownership
  base_commit: `40cca210e080aa46a89709347bb731611fe9d731`
  status: installed_effective_audit_complete; completed_count `20/20`
  design_intent: Deliver twenty independently reviewable medium optimizations or cleanups that measurably reduce work or narrow ownership and delete obsolete paths, without speculative abstractions or behavior drift.
  invariants: each counted tranche has explicit before/after ownership, removed or narrowed old path, focused validation, fixed reviewer approval and canonical Git merge; performance claims require a measurement boundary; runtime recovery, typed history, provider semantics and installed-state truth remain intact.
  prohibited_paths: no unbounded rewrite; no schema/state-machine expansion without present-tense evidence; no shared build artifacts between checkouts; no manual file copying in place of Git merge; no counting read-only audits, cosmetic churn or test-only edits as a tranche.
  next_action: None; the 20-tranche program is complete and installed effective.
  validation: All twenty tranche records have merged status, a fixed reviewer, focused validation evidence and owner/canonical commit evidence. All twenty canonical merge commits are ancestors of `2f3f1ecba8c7697dc8311badb19467104a115faa`; `git diff --check` passed. Complete Capsule packaging rebuilt renderer, release app-server, Electron payload, default configuration and signed helper from canonical source. Capsule schema v2, 293 manifest entries, app-server arm64 payload, deep/strict code signature and source commit were verified before activation. Restart request `call_367769580fc24ab7aa2a23b396a39b8f` completed `committed_active`. Launcher externalCurrent, selected and activeLaunch agree on release `sha256:110d999b9249452cb86c5eb71e433aa81af9e05f2995a521d9539014c1c475e6`, externalPrevious retains `sha256:3694141b20ef2714efe8cc8b5f417224bbc60fe45c1600b7e98ae9eb7ce72354`, pendingSelection is empty and phase is running. Installed self-debug attached to the exact artifact renderer URL with Electron 37.10.3; Sidebar, Conversation, Thread Analysis, Browser and Terminal views rendered without alerts, completed command/exit history remained visible, and console stayed at zero errors/warnings.
  commit: latest canonical head `2f3f1ecba8c7697dc8311badb19467104a115faa`

- id: code-health-01-sidebar-subtree-metrics
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `perf/sidebar-shared-index`
  task_type: frontend_performance
  depends_on: canonical `40cca210e080aa46a89709347bb731611fe9d731`
  files: root-worker sidebar tree projection/types, AgentTree renderer, focused tests/benchmark
  base_commit: `40cca210e080aa46a89709347bb731611fe9d731`
  status: merged
  next_action: Include in the next batched Runtime Capsule delivery after the active first tranche batch is merged.
  validation: Owner moved descendant counts to final post-order projection, deleted recursive render-time counting, preserved duplicate-root recomposition, and obtained fixed reviewer Pass. Focused frontend tests passed 373/373; production renderer build and diff check passed. Deep-chain visits changed from 4,950/124,750/499,500/1,999,000 at 100/500/1,000/2,000 nodes to 100/500/1,000/2,000 field reads; wide trees remain linear.
  commit: owner `854053626c6aa1f908492ef8fff0e814459b80dc`; canonical merge `876082723e8df413c501914bbfc8788b3e576f5f`

- id: code-health-02-poll-event-single-projection
  owner: /self/owner_dev_2
  reviewer: /self/owner_dev_2/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-2
  branch: `perf/terminal-focus-avoid-thread-read`
  task_type: backend_performance
  depends_on: canonical `40cca210e080aa46a89709347bb731611fe9d731`
  files: session pending-input poll-event count/payload projection and focused tests
  base_commit: `40cca210e080aa46a89709347bb731611fe9d731`
  status: merged
  next_action: Include in the next batched Runtime Capsule delivery.
  validation: Count-only Init Context reads now clone zero command-output bodies; single-pass poll projection reduces a 100-payload case from about 301 payload clones to 101 while preserving singular wake-source/fallback and full event ordering. New 100x64KiB regression passed; eight focused poll_event tests passed. Four existing active-turn timing tests fail before the changed projection with `NoActiveTurn` and reproduce independently. Debug app-server build, diff check and two fixed-reviewer passes succeeded.
  commit: owner `ec4bab35efe7399b748497e10900d1242ba77013`; canonical merge `f53e965a6d7800be47e2da8c042de707a06d2e94`

- id: code-health-03-agent-tool-display-lifecycle-helper
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `perf/thread-list-live-overlay-concurrency`
  task_type: tool_service_code_health
  depends_on: canonical `40cca210e080aa46a89709347bb731611fe9d731`
  files: tool-service agent domain display lifecycle construction and focused tests
  base_commit: `40cca210e080aa46a89709347bb731611fe9d731`
  status: merged
  next_action: Include in the next batched Runtime Capsule delivery; retain the pre-existing tool-service test-harness compile blocker as a candidate cleanup.
  validation: File-private `BuiltinToolDisplayLifecycle` now uniquely shapes started/completed/failed display events while handlers retain runtime calls and output/error mapping. Twelve production constructor sites collapse to one helper; fixed reviewer passed. Debug app-server build and diff check passed. Added three golden event-shape/sequence tests, but the codex-tool-service test target remains blocked by pre-existing unrelated test-only missing dev dependencies/imports/trait methods; none of the reported errors are in this diff.
  commit: owner `4884cb304b817f4ed9051b94f9c6c163231ae728`; canonical merge `0f26786dc1d6e5004bdcb3674ad5fca30242362e`

- id: code-health-04-conversation-measurement-batching
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `perf/code-health-04`
  task_type: frontend_performance
  depends_on: canonical `f53e965a6d7800be47e2da8c042de707a06d2e94`
  files: Conversation visible-cell measurement scheduling and focused tests only
  base_commit: `f53e965a6d7800be47e2da8c042de707a06d2e94`
  status: merged
  next_action: Include in the next batched Runtime Capsule delivery.
  validation: Conversation-specific RAF batch dedupes latest element by cellId, groups connected layout reads and publishes one parent update. In a 100-cell mount + same-frame resize scenario, work changes from 200 reads/200 updates to 100 reads/1 update. Focused Conversation/scroll/virtualization tests passed 84/84; production renderer build and diff check passed. Fixed reviewer initial and follow-up Pass.
  commit: owner `500b8219539d6718c6792d91273b6368dfbc35b5`; canonical merge `c97e89b5054215e855b75ebfa9593d36f051ca30`

- id: code-health-05-history-length-accessor
  owner: /self/owner_dev_2
  reviewer: /self/owner_dev_2/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-2
  branch: `code-health-05`
  task_type: backend_performance
  depends_on: canonical `f53e965a6d7800be47e2da8c042de707a06d2e94`
  files: sampling/history length read boundary and focused tests only
  base_commit: `f53e965a6d7800be47e2da8c042de707a06d2e94`
  status: merged
  next_action: Include in the next batched Runtime Capsule delivery.
  validation: Four length-only `clone_history().raw_items().len()` calls now read copied usize through the existing state mutex; prompt-producing clones remain. Authority/focused compact-recovery tests, debug app-server build, rustfmt check and diff check passed. Fixed reviewer Pass.
  commit: owner `496d3900b`; canonical merge `05a3ad26026d76449b790d57668673bf202a8ab3`

- id: code-health-06-protocol-legacy-projection-ownership
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `code-health-06`
  task_type: cross_layer_code_health
  depends_on: canonical `f53e965a6d7800be47e2da8c042de707a06d2e94`
  files: app-server-protocol event-item projection, thread-history dispatch/replay consumers, app-server live thread processor consumer, and focused tests
  base_commit: `f53e965a6d7800be47e2da8c042de707a06d2e94`
  status: merged
  next_action: Include in the next batched Runtime Capsule delivery.
  validation: Canonical event_item_projection now owns legacy user/agent payload conversion and structured suppression; live/replay retain orchestration and historical differences. Focused legacy tests passed 31/31, debug app-server build and diff check passed. Fixed reviewer found and closed a live empty-AgentMessage regression, then returned final Pass.
  commit: owner `56123a4559428544aabc14b3ccb26dee20534454`; canonical merge `e101065fb244029899392dffe2c7330e8ef1c69a`

- id: code-health-07-backend-ranked-cleanup
  owner: /self/owner_dev_2
  reviewer: /self/owner_dev_2/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-2
  branch: `code-health-07`
  task_type: backend_performance_or_code_health
  depends_on: canonical `05a3ad26026d76449b790d57668673bf202a8ab3`
  files: thread-service goal continuation candidate/reservation checks and focused goal tests
  base_commit: `05a3ad26026d76449b790d57668673bf202a8ab3`
  status: merged
  next_action: Include in the midpoint batched Runtime Capsule delivery.
  validation: Candidate now performs one full pending gate and one authoritative goal read; reservation performs one full pending recheck and the post-reservation goal DB barrier remains. Steady goal reads improve about 4 to 2 and pending gates 3 to 2. Three focused continuation tests, including dynamic goal-stop-after-reservation with exact two-read assertion and cleanup/no-launch proof, passed using checkout-local Cargo target; debug app-server build, format and diff checks passed. Fixed reviewer initial, final and validation-increment reviews all Pass.
  commit: owner commits `00ef8a105649257fe250a7fedaeeb08410462cfb`, `d4424d5066c56b5ac9a218e381fb3b619ce5a74c`; canonical merge `28ac443be0da07cf44d05e0ce68cc27241a6cf56`

- id: code-health-08-conversation-projection-prepass
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `perf/code-health-08`
  task_type: frontend_performance
  depends_on: code-health-04 merged at `c97e89b5054215e855b75ebfa9593d36f051ca30`
  files: conversation projection and tool-presentation lookup helper plus focused tests; measurement scheduling excluded
  base_commit: `c97e89b5054215e855b75ebfa9593d36f051ca30`
  status: merged
  next_action: Include in the next batched Runtime Capsule delivery.
  validation: Invocation-scoped prepass replaces independent command/history/canonical-tool/compact/superseded scans and deletes the single-caller command lookup wrapper. Proxy reads improve from 5N to 2N without compact and about 5N to N+3 with a latest compact boundary. Focused frontend suites, production renderer build and diff check passed; fixed reviewer Pass.
  commit: owner `bbc76dfb2549f8f40dfc7a7f6e6f324b13c14781`; canonical merge `07d4db49eb9c3a7a38773c46bfc04860b1f4b044`

- id: code-health-09-usage-snapshot
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `code-health-09`
  task_type: backend_performance_and_runtime_boundary_cleanup
  depends_on: canonical `e101065fb244029899392dffe2c7330e8ef1c69a`
  files: narrow live usage runtime/session snapshot and direct app-server consumers; excludes protocol projection ops
  base_commit: `e101065fb244029899392dffe2c7330e8ef1c69a`
  status: merged
  next_action: Include in the midpoint batched Runtime Capsule delivery.
  validation: One copied usage snapshot now replaces token/context split reads across four production consumers and cold resume/running attach/fork replay. Counting tests prove Exclude and token-none gated modes avoid context construction; focused usage/replay/resume tests and debug app-server build passed. Four broad resume failures reproduce outside the usage diff; two fork tests are blocked before usage by existing agent-path uniqueness. Fixed reviewer closed duplicate cold-resume reads, rustfmt churn and an omitted turn-attribution argument, then final Pass.
  commit: owner `43a89e9a0e07ccc4a536305607c6ccef636098c4`; canonical merge `4e1991f430a0828137f3377f84068167a1617caf`

- id: code-health-10-conversation-keyed-reuse
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `perf/code-health-10-sidebar-index`
  task_type: frontend_performance
  depends_on: code-health-08 merged at `07d4db49eb9c3a7a38773c46bfc04860b1f4b044`
  files: sidebar navigation derived index in thread.ts, App consumers, Panels selected-project lookup, focused tests
  base_commit: `07d4db49eb9c3a7a38773c46bfc04860b1f4b044`
  status: merged
  next_action: Include in the next batched Runtime Capsule delivery.
  validation: One O(T+N) ephemeral index now owns expandability, parent and project membership facts; reveal is O(depth) and Panels receives only selectedProjectId. Old collect/treeContains/raw-thread map scans are deleted. Focused tests passed 444/444, production renderer build and diff check passed. Fixed reviewer found one test-helper prop omission; owner fixed it and reviewer returned final Pass.
  commit: owner `207b16aa8ea6134df2c689a8eab8e6f2bc79bf06`; canonical merge `8b2fce305cae190d3c24243c5e69ebf4af4362b7`

- id: code-health-11-browser-tab-selection-projection
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `perf/code-health-11-browser-selection`
  task_type: frontend_code_health_and_performance
  depends_on: canonical `8b2fce305cae190d3c24243c5e69ebf4af4362b7`
  files: BrowserPanel tab/surface selection projection and focused tests only
  base_commit: `8b2fce305cae190d3c24243c5e69ebf4af4362b7`
  status: merged
  next_action: Include in the next batched Runtime Capsule delivery.
  validation: Single-pass private selector now produces normalized active, surface active, rendered tabs and detached facts; normalize/apply/render share it while address consumes surface active and local-error clearing consumes backend normalized active. Proxy tests show 100 indexed reads for 100 tabs per resolver/normalizer versus prior 3N–4N target shape. Focused tests passed 80/80, production renderer build and diff check passed; fixed reviewer Pass.
  commit: owner `f8a66ed20b4f4914519448231a9c9fbf5cec08c7`; canonical merge `80074e4fee56f51a396ebd07026fbf8a19a85938`

- id: code-health-12-frontend-ranked-cleanup
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `perf/code-health-12-terminal-replay`
  task_type: electron_terminal_performance
  depends_on: canonical `28ac443be0da07cf44d05e0ce68cc27241a6cf56`
  files: electron terminal replay accumulator and focused Node tests only
  base_commit: `28ac443be0da07cf44d05e0ce68cc27241a6cf56`
  status: merged
  next_action: Include in the midpoint complete Runtime Capsule and installed-state validation.
  validation: Private bounded replay chunks replace cumulative Buffer.concat for live tabs and command cache. 10MiB/1KiB old path copied about 9.509GiB; new hot append performs zero Buffer.concat and one 1MiB snapshot materialization. Descriptor+cache over-cap merge also avoids intermediate 1.5–2MiB buffers. Terminal Node tests passed 55/55, preload 3/3, renderer terminal 21/21, syntax and diff checks passed. Fixed reviewer completed three Pass rounds.
  commit: owner `ab45be64438bb400e63629d224ac235b2ae81f90`; canonical merge `ea093fc371d7c1ca8e50093b6964697c382b221d`

- id: code-health-13-live-presentation-name-read
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: pending owner branch containing `914089fe6ba948417e4f1987a015c1c96adf583a`
  task_type: backend_runtime_boundary_performance
  depends_on: code-health-09 merged at `4e1991f430a0828137f3377f84068167a1617caf`
  files: narrow live presentation/name read and listener reconciliation consumers; no history/wire changes
  base_commit: `4e1991f430a0828137f3377f84068167a1617caf`
  status: merged
  next_action: Include in the midpoint batched Runtime Capsule delivery.
  validation: Writer audit proved explicit/auto native and external name mutations, restore/attach/import and append fallback all update live presentation. Listener attach and reconciliation now read copied name via narrow LiveThreadPresentationRuntime; only rollback retains full history read. Focused name projection, native/external auto-name and explicit rename tests plus debug app-server build passed; one external notification test timed out once and passed immediately alone. Fixed reviewer removed an unnecessary LiveThreadHandle expansion and returned final Pass.
  commit: owner `914089fe6ba948417e4f1987a015c1c96adf583a`; canonical merge `a87e12570c8d0572b74380bc33d8dd3557215e8e`

- id: code-health-14-backend-ranked-cleanup
  owner: /self/owner_dev_2
  reviewer: /self/owner_dev_2/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-2
  branch: `code-health-14`
  task_type: backend_performance_or_code_health
  depends_on: canonical `28ac443be0da07cf44d05e0ce68cc27241a6cf56`
  files: app-server thread goal processor set/clear materialization resolver and focused tests
  base_commit: `28ac443be0da07cf44d05e0ce68cc27241a6cf56`
  status: merged
  next_action: Include in the midpoint complete Runtime Capsule delivery.
  validation: Goal set/clear now resolve one request-scoped DB/path/live-cold fact. Live lookups improve 2 to 1; cold failed-live and path lookups each 2 to 1. Counting tests plus live/cold set/clear integrations cover ephemeral no-fallback, missing typed error and ordered notification behavior. Checkout-local debug app-server build, formatting and diff checks passed. Fixed reviewer completed final Pass.
  commit: owner `6f80d145f725fc08da9f95648460aa6ea717a890`; canonical merge `7bfad436808d94a455095fb98f8a3c46baba5ead`

- id: code-health-15-native-resume-live-snapshot
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `code-health-15`
  task_type: backend_runtime_performance
  depends_on: canonical `a87e12570c8d0572b74380bc33d8dd3557215e8e`
  files: app-server native resume source projection and focused tests; existing snapshot API only
  base_commit: `a87e12570c8d0572b74380bc33d8dd3557215e8e`
  status: merged
  next_action: Include in the midpoint complete Runtime Capsule delivery.
  validation: Cold native resume now reads one existing LiveThreadSnapshot and reuses its session/config/source/root-agent/policy facts, reducing inspection lookups 3 to 1 and config reads 2 to 1. Two focused resume tests and debug app-server build passed; project-role resume test reached the path but failed on a pre-existing agent_path fixture expectation. Diff check and fixed-reviewer Pass completed.
  commit: owner `d414b9507201ba56a84fced4cc1eb2e079b9aae5`; canonical merge `4e02350a932c28d04b1b9b5d70df25d503d13106`

- id: code-health-16-git-graph-anchor-prepass
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `perf/code-health-16-git-anchor-prepass`
  task_type: frontend_performance
  depends_on: canonical `ea093fc371d7c1ca8e50093b6964697c382b221d`
  files: RightPanel Git graph visual-model anchor projection and focused tests only
  base_commit: `ea093fc371d7c1ca8e50093b6964697c382b221d`
  status: merged
  next_action: Include in the midpoint complete Runtime Capsule delivery.
  validation: Two invocation-scoped O(N) passes replace per-run nearest-mainline scans. Indexed reads improve 14,520 to 240 at N=120 and about 1,001,000 to 2,000 at N=1,000. Boundary/path goldens and focused RightPanel tests passed 82/82, production build and diff check passed. Fixed reviewer completed final Pass after a test-golden coordinate correction.
  commit: owner `7f4f9e9a9e8497f7bad5952fd6f6a1f9cae5ad36`; canonical merge `f1856e6de5a84adf8ad583f65a28e98bfcdf461a`

- id: code-health-17-thread-read-live-snapshot-reuse
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `code-health-17`
  task_type: backend_runtime_performance
  depends_on: code-health-13 merged and canonical `4e02350a932c28d04b1b9b5d70df25d503d13106`
  files: thread/read live snapshot projection in listing.rs and focused tests
  base_commit: `4e02350a932c28d04b1b9b5d70df25d503d13106`
  status: merged
  next_action: Include in the complete Runtime Capsule delivery.
  validation: read_thread_view now passes its first copied LiveThreadSnapshot into the renamed runtime projection helper, deleting the second metadata/config lookup while leaving display snapshot separate. Five focused loaded/cold/includeTurns tests and debug app-server build passed; two unrelated tests fail on existing init-only display expectation and durable retry timeout. Target formatting and diff checks passed; fixed reviewer Pass.
  commit: owner `4149efb94d7d0474be5d9f4622c79b9507de40b3`; canonical merge `c07e006e681474eff4eba42831ca3f9cd53422a2`

- id: code-health-18-backend-final-ranked-cleanup
  owner: /self/owner_dev_2
  reviewer: /self/owner_dev_2/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-2
  branch: `code-health-18`
  task_type: backend_performance_or_code_health
  depends_on: canonical `7bfad436808d94a455095fb98f8a3c46baba5ead`
  files: app-server listener lifecycle session identity reads and focused tests
  base_commit: `7bfad436808d94a455095fb98f8a3c46baba5ead`
  status: merged
  next_action: Include in the complete Runtime Capsule delivery and final audit.
  validation: Listener attach retains two independent identity fences but uses narrow live_thread_info, reducing config snapshot materialization from 2 to 0 on first attach and 1 to 0 on fast reuse. Production behavior tests cover fast reuse, replacement generation, pending unload, second-fence rollback, None handle and closed connection; adjacent unload/removal suites and debug app-server build passed. Fixed reviewer completed final Pass.
  commit: owner commits `530a7f9740d20a9a4ce854a192b194797a0f3301`, `09d0707a4ea0f73ab34851d69ce66c7b601da363`; canonical merge `2f3f1ecba8c7697dc8311badb19467104a115faa`

- id: code-health-19-frontend-final-ranked-cleanup
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `perf/code-health-19-cwd-tree-expanded-set`
  task_type: frontend_performance
  depends_on: canonical `f1856e6de5a84adf8ad583f65a28e98bfcdf461a`
  files: RightPanel CWD tree expanded-membership projection and focused tests
  base_commit: `f1856e6de5a84adf8ad583f65a28e98bfcdf461a`
  status: merged
  next_action: Include in the complete Runtime Capsule delivery.
  validation: Panel invocation builds one short-lived expanded-path Set and recursive rows use O(1) membership; string[] remains sole state authority. All-expanded chain reads improve 7,260 to 120 at N=120, 500,500 to 1,000 at N=1,000 and 12,502,500 to 5,000 at N=5,000. Focused tests passed 85/85, production build and diff check passed; fixed reviewer Pass.
  commit: owner `a209b3f3259fb980859784d99793ba3ff2e8c28d`; canonical merge `ebf568f514972d2ec825577ae7708c501b24d138`

- id: code-health-20-ephemeral-fork-config-snapshot
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `code-health-20`
  task_type: backend_runtime_performance
  depends_on: canonical `c07e006e681474eff4eba42831ca3f9cd53422a2`
  files: app-server ephemeral fork response config snapshot reuse and focused tests
  base_commit: `c07e006e681474eff4eba42831ca3f9cd53422a2`
  status: merged
  next_action: Include in the complete Runtime Capsule delivery.
  validation: Ephemeral fork now reads one config snapshot and persistent fork remains at one. A shared private helper applies source/root facts, and reviewer-identified response policy fields were moved from older session_configured generation to the selected copied snapshot. Debug app-server build, diff check and two chat-fork tests passed. Six project-root fork tests are blocked before the changed path by an existing agent-path persisted ownership conflict. Fixed reviewer found the generation issue and returned final Pass after correction.
  commit: owner `dae6e8f60fcbbbeb830c3dbcb505675955229f41`; canonical merge `a88929ecf3786485976516de501cd1e62c913f73`

- id: imagegen-local-reference-content-type
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `perf/thread-list-live-overlay-concurrency`
  task_type: cross_layer_image_upload_bugfix
  depends_on: canonical `55ae5d5cca7c5099cef4b07bab24e7c108022051`; installed standalone `image_gen.imagegen` implementation
  files: ImageGen local reference validation/MIME sniffing, Images request multipart construction, focused mock-wire tests as proven by diagnosis
  base_commit: `55ae5d5cca7c5099cef4b07bab24e7c108022051`
  status: installed_effective
  design_intent: The formal `referenced_image_paths` contract must accept valid sandboxed local PNG/JPEG references and send their validated bytes with the exact Images API content type and field contract, while preserving current path containment, symlink, size, count, recent-N, inline-result and artifact-save semantics.
  current_problem_model: Two standard local PNG files are accepted as paths but the ImageGen bridge immediately returns `Unsupported content type` before a valid reference-conditioned generation request. The likely boundary is local MIME sniffing, multipart part construction, or the reference-edit endpoint request contract rather than model capability.
  invariants: validate supported image bytes rather than trust extension alone; preserve containment/symlink/32MiB/max-5/recent-N rules; preserve prompt-only generation and single/multi-reference ordering; keep typed upstream failures and successful inline image plus best-effort artifact; retain ChatGPT-auth first-party endpoint behavior.
  prohibited_paths: no base64-in-prompt workaround; no extension-only acceptance; no arbitrary octet-stream; no frontend fake; no second upload stack; no fixture-specific branch; no schema expansion without evidence.
  regression_matrix: PNG/JPEG; extension-byte mismatch; unsupported bytes; oversize; symlink/escape; single/multi-reference; recent-N plus explicit; prompt-only; multipart field/header/byte assertions; success inline/artifact; upstream typed 4xx.
  next_action: None; local PNG reference edit, first-party JSON wire contract, public/custom multipart isolation and input validation are installed and accepted.
  validation: Root cause confirmed against official Python/Node serializers: one image uses multipart field `image`, arrays repeat `image[]`; Morpheus incorrectly used `image[]` for every request. Owner changed only the shared Images multipart serializer and local-reference size guard. Serializer now decodes real bytes, requires declared and decoded MIME equality, accepts PNG/JPEG/WebP, rejects GIF/non-image/header injection/mismatch/empty inputs, preserves ordered bytes and filenames, and uses `image` for one versus `image[]` for multiple. Local references now have an inclusive 32 MiB limit. Model-service focused tests, tool-service library check, debug app-server build and diff check passed. The broader tool-service test target is blocked by pre-existing test-only missing dependency/import errors, not this diff. Fixed reviewer completed multiple rounds, closed MIME-trust/binary-fixture issues and returned final Pass including lockfile review.
  commit: owner `08e57b89492d34ba60073b9cc032e0e32d61e239`; canonical merge `e8a4335ea6eee86e834f0a792a8c8a61a8b6eac6`
  installed_acceptance: Complete Capsule `sha256:9c73c316c3bcfd889599e89dcba3dec0645cd60a6bb5cea5b3d401b64bbb1064` from canonical `e8a4335ea6eee86e834f0a792a8c8a61a8b6eac6` activated through restart request `call_7cede47e5f424daf857ebc9e8789b38b` as `committed_active`; control externalCurrent/selected/activeLaunch agree and phase is running. Real built-in ImageGen edit with valid local PNG `/Users/bytedance/.morpheus/generated_images/morpheus-ui-redesign-baseline-2026-10-21.png` (1728x1085 RGB, 344,536 bytes) still returned exactly `Unsupported content type`. The first fix is therefore insufficient or the live path uses a different serializer/first-party contract; task returned to owner for sanitized installed-wire evidence and a second review cycle.
  first_party_json_delivery: Installed call `call_9db422e7a34340e39ed7c77ceb8d421b` proved the new Capsule path and failed after 1.94 seconds at the ChatGPT backend. The actual base is exact `https://chatgpt.com/backend-api/codex`; official Codex first-party tests use JSON `images: [{image_url}]`, not the public Platform multipart contract. Owner commit `26962eb419e0896a90be5f87aa91a5eee0d2ef17` makes only exact normalized `CHATGPT_CODEX_BASE_URL` edits use that JSON shape, preserves original data URLs and order, omits `output_format`, keeps public/custom multipart and prompt-only generation unchanged, and shares the hardened image validator. Transport fixtures reject first-party multipart with the observed 415-style body and assert exact JSON endpoint/body; custom multipart and generation JSON are also covered. Fixed reviewer passed. Owner and canonical model-service suites passed 7/7, debug app-server builds and diff checks passed. Canonical merge is `40cca210e080aa46a89709347bb731611fe9d731`.
  installed_final_acceptance: Complete Capsule `sha256:3694141b20ef2714efe8cc8b5f417224bbc60fe45c1600b7e98ae9eb7ce72354` from canonical `40cca210e080aa46a89709347bb731611fe9d731` activated through restart request `call_31b2995f4a35403b8612472e8c353a6f` as `committed_active`; Launcher externalCurrent/selected/activeLaunch agree and phase is running. Repeating the same built-in edit with local PNG `/Users/bytedance/.morpheus/generated_images/morpheus-ui-redesign-baseline-2026-10-21.png` succeeded, returned inline attachment `img-33bb4852da2544d8b79ffa535d88406f`, and saved valid RGB PNG `/Users/bytedance/.morpheus/source_workspace/generated_images/01a08b3c-f5de-7ae3-99e3-b72f4f0a6c7b/call_eb8ce8020d6445578f776b73c30c5496.png` at 1582x994, 1,648,294 bytes. The fixed dev checkout was fast-forwarded to canonical.

- id: conversation-items-right-panel-redesign
  owner: /self
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: canonical integration branch
  task_type: ui_design
  depends_on: installed runtime baseline `sha256:b82ef0b07943e51bcb7a9eb8d9b3ce78ee9343571d820ac82cebbdf691d82ee8`; stable minimal/clear UI preferences
  files: design-only baseline capture and generated full-app mockup; no product code
  base_commit: `03fb574d3b3a1f82579d531f4e0e34112aa8c981`
  status: design_complete_pending_user_review
  design_intent: Preserve the left navigation as a truthful parent/subagent hierarchy tree and preserve elliptical workspace-tab behavior, while establishing a coherent conversation-item grammar and a clearer operational right-panel inspector.
  invariants: agent hierarchy is not flattened into projects/files/tasks; workspace tabs retain switch/close/add semantics; conversation items preserve authorship, causal order, typed status and expandable audit evidence; ImageGen arguments/status/result remain one item; the right rail retains Thread Analysis, File Preview, Git Changes, Browser, Terminal and Workflow; composer behavior remains unchanged.
  prohibited_paths: no generic dashboard/hero; no identical chat-bubble or card treatment for every event; no nested-card inspector wall; no invented runtime capabilities or simulated desktop actions.
  next_action: Await user review. If implementation is requested, convert the accepted mockup differences into a product interaction contract and owner brief before changing frontend code.
  validation: Captured the real installed Electron baseline at 1728x1085 using CDP. Observed 296px left region, 953px conversation, 471px right region, pill workspace tabs, anchored composer, current Thread Analysis/Plan/Context/Activity facts and the far-right view rail. Generated one cohesive full-window contextual redesign and reviewed it against the stated semantic invariants.
  commit: design artifact only
  artifacts: baseline `/Users/bytedance/.morpheus/generated_images/morpheus-ui-redesign-baseline-2026-10-21.png`; redesign `/Users/bytedance/.morpheus/source_workspace/generated_images/01a08b3c-f5de-7ae3-99e3-b72f4f0a6c7b/call_cecb9383e0684e9bbb09dfc3e0adfcb5.png`

- id: composer-service-tier-thread-persistence
  owner: /self/owner_dev_2
  reviewer: /self/owner_dev_2/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-2
  branch: `perf/terminal-focus-avoid-thread-read`
  task_type: cross_layer_configuration_persistence_bugfix
  depends_on: canonical `03fb574d3b3a1f82579d531f4e0e34112aa8c981`
  files: composer run configuration, typed turn/session configuration, thread read/resume persistence and hydration, focused frontend/backend tests
  base_commit: `03fb574d3b3a1f82579d531f4e0e34112aa8c981`
  status: installed_effective
  design_intent: A thread's explicit Fast/service-tier selection is a backend-recognized typed configuration fact, remains effective and visibly truthful across later turns, reload, cold resume, thread switching and Runtime restart, and changes only through an explicit user selection or existing capability normalization.
  current_problem_model: The installed composer shows `Fast`, corresponding to `service_tier=priority`, but no tier/model-speed browser storage exists. The likely gap is between per-turn override, session configuration mutation/persistence, thread read/resume projection, or frontend hydration; diagnosis must locate the real boundary.
  invariants: request tier and UI agree; threads remain isolated; clear/default and unsupported-model behavior retain existing semantics; model/provider/reasoning persistence does not regress; historical request facts are not rewritten.
  prohibited_paths: no local/session storage fake; no display-label or specific-model branching; no second configuration truth; no display-only or request-only partial fix; no unrelated composer redesign.
  regression_matrix: selected Fast on current and next turn; reload; cold resume; switch away/back; thread isolation; restart-equivalent persisted fixture; clear/default; unsupported provider/model; model switch; existing model/reasoning/provider selections; new-thread inheritance according to current contract.
  next_action: None; installed legacy cold restore now hydrates and displays Fast from the atomic state DB fallback.
  validation: Initial owner diagnosis found canonical already contains `5e11bef8c` through merge `7845249052`; frontend focused 118/118, backend exact full-restart E2E and renderer build passed, and fixed reviewer initially returned Pass/no-code. PM then built and activated complete Capsule `sha256:616cf65b4ec067b6bd679f35ef50ab10c3db677e81bade9a0ee998435af05041` from canonical `03fb574d3`. Control `externalCurrent`, `selected`, `activeLaunch`, renderer URL and payload app-server all proved the new release active. Real installed cold restore contradicted the tests: before restart the `/self` composer showed `GPT-5.6-Sol · openai · low · Fast`; after restart the same thread showed only `GPT-5.6-Sol · openai · low`. Owner traced the legacy gap: state DB held the complete atomic priority config but history lacked the new typed fact, while cold thread/read returned only the history projection. Commit `295a0f359` makes a complete history fact win and falls back to the complete DB object only when the fact is absent; no field merge. Fixed reviewer passed. Owner and canonical focused backend E2Es, frontend 118/118, debug app-server build, renderer build and diff check passed. PM merged as `cffd19a1e`, built and activated complete Capsule `sha256:3bec9af5221998f583b72d6ea538cee5f02d5fac4a914361e6328934e56a2d47`; installed `/self` cold restore again displays `GPT-5.6-Sol · openai · low · Fast`.
  commit: owner `295a0f35906683eb579e8836dc98043d444b0754`; canonical merge `cffd19a1e0e18dc5ac2c43c0e8288c9b57375ce5`

- id: imagegen-tool-call-item-projection
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `perf/thread-list-live-overlay-concurrency`
  task_type: cross_layer_display_bugfix
  depends_on: canonical `990bda046cb94e1595fe899ab6d3e43dc08bb587`; existing ImageGen inline result rendering
  files: ImageGen EventMsg/ResponseItem to ThreadItem projection and conversation normalization/rendering; focused live/reload tests
  base_commit: `990bda046cb94e1595fe899ab6d3e43dc08bb587`
  status: installed_effective
  design_intent: Every actual ImageGen invocation must appear at its causal timeline position as one typed tool-call audit item. That same item directly shows the structured invocation parameters (including prompt and any referenced-image/count selection), running/completed/failed status, and the returned generated image inline. Long parameters may be collapsed but remain fully inspectable; the image must not be reduced to a file link or separate orphan attachment. Live and reload views must agree.
  current_problem_model: Installed `/self` rollout contains `response_item.function_call(name=imagegen, namespace=image_gen, call_id=call_af545...)` and typed `event_msg.image_generation_end(status=completed)` with durable image URL/path, but the mounted conversation contains no ImageGen tool row. The final assistant message and file link are visible, proving generation succeeded; the missing layer is typed call/end projection or conversation normalization/rendering, not virtual-list reachability.
  invariants: use call_id to associate invocation/start/end/result into exactly one item; preserve causal ordering; show real invocation arguments without displaying base64 as text; failures remain visible and are not rendered as success; live and cold/reload projection match; image bytes/path do not require raw JSON or assistant-text parsing; existing command/function/custom tool items and URL/path-backed image rendering remain unchanged.
  prohibited_paths: no assistant Markdown/file-link workaround; no raw rollout JSON parsing in the client; no title/text inference; no duplicate synthetic call on reload; no generic tool regression; no unrelated conversation redesign.
  regression_matrix: running call with parameters; completed call with parameters plus inline image and saved path; failed call with parameters plus error and no success image; long prompt collapsed/expanded; referenced-image/count arguments; two sequential ImageGen calls; reload/cold history with exactly one item per call; ordering beside assistant/user/tool rows; missing/malformed end payload; existing command and generic function tool rows.
  next_action: None; final live/reload installed acceptance passed.
  validation: Installed self-debug on 2026-10-21 first found no ImageGen conversation item. Rollout `compact-000242.jsonl` contained the authoritative function call and completed end. The initial owner implementation correctly fixed persisted/cold projection, safe arguments/result and inline image rendering, but real call `call_0050e7a064ae44568c6a10801575ee6d` remained absent from live and reload DOM even though installed `thread/read` returned the item. The final root cause was the app-server live event switch dropping `ImageGenerationBegin/End`, not frontend virtualization. Follow-up owner commit `6b830b902` projects those events through existing `ItemStarted/Completed` in both live forwarding paths and adds call-id terminal-monotonic frontend merge so a late Core item cannot overwrite safe typed fields with null/base64. No schema, cold read or ToolRow change. Fixed reviewer passed. PM verified the design invariants, merged as `9ef2ba5b8`, and canonical protocol ImageGen tests 4/4, frontend thread/conversation tests 426/426 and diff check passed. Complete Capsule `4cda3f40…` activated with restart request `call_7df8f8aa18774f459fddf242e8d6f6a5` as `committed_active`. Real installed call `call_28d5291c2dcd4200b96bd335f9365c73` appeared immediately in the current `/self` turn as exactly one completed Image generation row; expansion showed the full safe prompt, saved path, `imageAvailable: true` and a 1254×1254 inline PNG. Reload preserved exactly one identical row and image. Console had zero errors.
  commit: initial owner `a71b470159d6fd55f273b5913bb36bafa79f02dc`; initial canonical merge `32325c731f24dc083a187f72aca495043aae4c37`; final live owner `6b830b90291d98f44ed51430aa622b761a7dd88f`; final canonical merge `9ef2ba5b8fc8e81836b372302f363a0a90ea5499`

- id: legacy-compact-tools-backfill
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `perf/sidebar-shared-index`
  task_type: runtime_context_transparency_bugfix
  depends_on: canonical `990bda046cb94e1595fe899ab6d3e43dc08bb587`; installed typed Initialization Tools preservation/UI
  files: authoritative ordinary-turn tool assembly, manual/pre-turn/mid-turn Compact call chain and successful history-replacement boundary; narrow typed injected-context discriminator/projection; existing Tools UI reuse; focused runtime/app-server/frontend tests
  base_commit: `990bda046cb94e1595fe899ab6d3e43dc08bb587`
  status: installed_effective
  design_intent: For a legacy thread that predates typed Initialization Tools, its first successful Compact after upgrade captures that Compact's real effective ordinary-turn tool surface as a truthful, explicitly labeled Compact-time display/audit snapshot. Existing initialization snapshots win; later Compacts preserve the first capture without recomputing or updating it.
  current_problem_model: The first legacy capture was correct, but the next Compact exposed a checkpoint completeness violation. The pre-Compact write-once presence check sees the canonical `compactionTools` item in the old live display and correctly avoids recapturing it; `replace_compacted_history` then persists a new compact segment containing the compact marker, post-compact response items and turn context but does not carry that display-only typed fact. The authoritative current head therefore loses the item, and both loaded live snapshot and cold read omit it. The fix belongs at the successful thread-service Compact history-replacement/checkpoint boundary, with lineage recovery for already-damaged heads.
  invariants: backfill only after successful Compact; existing `InitializationTools` or prior `CompactionTools` prevents another capture; first captured id/payload remains stable across later Compact/reload; specs come from the same authoritative effective assembly used by the ordinary turn; item is display-only and excluded from ResponseItem, provider/model context, compact prompt and token accounting; failed/cancelled Compact leaves no snapshot.
  prohibited_paths: no use of Compact request `tools=[]`; no second tool discovery/eligibility implementation; no title/raw-marker inference; no renderer or `thread/read` fake; no mutation of historical rollout files; no pre-success persisted side effect; no extra state machine or persisted flag when presence of the typed canonical item is sufficient.
  regression_matrix: legacy manual/pre-turn/mid-turn or automatic Compact success; failed/cancelled Compact; existing initialization snapshot; existing compaction snapshot; repeated Compact id/payload stability; empty/full function/custom/namespace surfaces including connector/skills eligibility; live/cold/reload projection; model-context and token-accounting exclusion.
  next_action: None; backend rollover recovery, loaded/persisted parity, frontend projection, placement and model-context exclusion are installed and accepted.
  validation: Owner completed implementation and fixed reviewer returned Pass. The first review found a high-risk stale-surface case when accepted pending connector mentions arrived; owner invalidated the prebuilt cache and rebuilds from full `sampling_request_input`. PM inspection then found pre-hook first-sampling reuse and manual Compact liveness risks. Follow-up separates pre-turn capture assembly from ordinary first sampling: ordinary sampling rebuilds after context persistence, SessionStart hooks and connector merge; capture uses `Option<&[ToolSpec]>`; manual capture assembly failure warns and passes None so Compact succeeds without a false snapshot; Some(&[]) remains a truthful empty capture. Added `ordinary_compact_succeeds_when_tool_capture_is_unavailable`. Fixed reviewer reapproved. Reported follow-up passes: new liveness test, 2 compaction tool tests, debug app-server build, targeted rustfmt and diff check. Earlier full matrix also passed: app-server pruning/projection, frontend 486/486 and schema fixture. PM merged through Git into canonical `03fb574d3b3a1f82579d531f4e0e34112aa8c981`. Combined canonical validation passed: frontend conversation/thread/component/contextUsage 504/504, debug app-server build, and the focused Rust chain covering compaction-tool, capture-unavailable liveness, ImageGen history replay and protocol schema fixtures all exited 0. In installed Capsule `4cda3f40…`, authenticated `thread/compact/start` on idle `/telebot` succeeded and compaction count advanced 21→22. The existing first capture remained exactly one typed `compactionTools` item with stable id `b8e08907-87b4-437d-8aee-0bba3ab20370`, preview `57 tool specifications captured at Compact time`, and a non-empty 502,029-character Tools payload. The UI exposed exactly one expandable `Compact-time Tools · Tools` row with per-tool audit blocks. Reload preserved the same id/payload. Both compact segment files contained zero `ResponseItem` and zero `TurnContext` occurrences of `Compact-time Tools`, confirming display-only/model-context exclusion.
  commit: initial `518c29a57bdfbd387c8e0c733d0de3405e20e9d0`; follow-up `5e11795ad2b350922ca010ff91469bbf253b9f35`; initial canonical merge `03fb574d3b3a1f82579d531f4e0e34112aa8c981`; checkpoint owner `85b74714917890f20a356c1f2c828da6ac688ced`; checkpoint canonical merge `c35d9ecef8e481d2b13460e09f7734495993c0d4`
  installed_position_followup: User rejected the installed position after acceptance: the exactly-one 57-tool row appears at the entire active segment top, but semantically belongs inside the latest Compact's Init Context block. Baseline and typed payload are correct. Follow-up brief forbids backend/schema changes and requires stable id/payload, lazy audit details, later-Compact/reload parity and model-context exclusion.
  position_followup_delivery: Owner commit `c6a1ddafb` adds a presentation-only typed anchor after compact marker/summary adjacency: it moves the original canonical compactionTools flat item after the first ordinary InjectedContext following the latest compact. It does not rebuild the item/payload or change InitializationTools; missing marker/tools/Init Context is a no-op. Fixed reviewer passed. Owner and canonical focused frontend suites passed 493/493, renderer production build passed with only the existing chunk-size warning, and diff check passed. Canonical merge is `102295a4a20b640a9cb3add00d5e0b43aeec5343`.
  checkpoint_followup: Installed acceptance after the position merge found current head `compact-000022.jsonl` lacks canonical item `b8e08907-87b4-437d-8aee-0bba3ab20370`, while ancestor `compact-000021.jsonl` retains the original 502,029-character payload. Owner read-only diagnosis confirmed this is durable segment rollover loss, not active-turn timing. The implementation brief requires same-id/payload carry, ancestor-lineage recovery on the next successful Compact, exactly-one live/cold parity, model-context exclusion, no historical-file mutation, no read-layer merge and no new schema/state machine.
  checkpoint_delivery: Owner commit `85b74714917890f20a356c1f2c828da6ac688ced` keeps production changes in `thread-service/src/session/events_history.rs`: a strict typed discriminator finds InitializationTools/CompactionTools in live display or, only when absent, the existing local rollout manifest lineage; the original EventMsg is persisted in the successful compact checkpoint batch and flushed before any recovered fact is appended to live display. Existing live facts are not appended again, lookup failure preserves Compact liveness, and model replacement remains ResponseItem-only. Tests cover three rollovers with stable id/payload, damaged-head ancestor recovery, InitializationTools, structured model-history exclusion, TurnContext ordering and app-server loaded/restart-equivalent cold read. Focused thread-service tests, app-server read test, frontend 493/493, debug app-server build and diff check passed. Fixed reviewer completed three rounds and returned final Pass. PM inspected the three-file diff and accepted the design with no prohibited-path violation.
  installed_checkpoint_acceptance: Complete Capsule `sha256:3b9bea776faa2f0fe0427721e8d5fe62df2bad39102df52337ecebad951f1445` from canonical `c35d9ecef8e481d2b13460e09f7734495993c0d4` activated through restart request `call_cb1a41e4ca994a3992ce861395ac1375` as `committed_active`; control externalCurrent/selected/activeLaunch and renderer URL agree, phase is running, console has zero errors. After `/telebot` became final/completed, manual Compact advanced the authoritative head from `compact-000022.jsonl` to `compact-000023.jsonl`. The new head and installed `thread/read` each contain exactly one original item id `b8e08907-87b4-437d-8aee-0bba3ab20370`, kind `compactionTools`, preview `57 tool specifications captured at Compact time`, sections length 502,029. However renderer reload plus explicit `/telebot` reselection still produced zero DOM matches for `Compact-time Tools`, so installed acceptance remains failed at the frontend projection/normalization layer and a same-owner follow-up is active.
  frontend_projection_delivery: Owner found the installed latest compact turn order is canonical Tools before marker/summary/ordinary Init Context. Existing conversation projection sliced that turn from the marker before the anchor ran, so the canonical item was silently discarded. Commit `0e5e64008e89ccc940847cde775edca66c6dfdb3` narrowly rescues only the original prefix object matching the canonical id and exact InitializationTools/CompactionTools kind, deduplicates if the retained slice already contains it, and lets the existing anchor place it after ordinary Init Context. Other prefix items remain pruned; provisional continuation is still determined only from marker-following retained items. Fixed reviewer found and closed the provisional-continuation issue, then returned Pass. Owner and canonical focused frontend suites passed 495/495, production builds passed with only the existing chunk-size warning, and diff check passed. Canonical merge is `55ae5d5cca7c5099cef4b07bab24e7c108022051`.
  installed_final_acceptance: Complete Capsule `sha256:7ab4f459b368d452e4b7b3cc15d2bad58c907bf78b6f8642903288ed07910b7b` from canonical `55ae5d5cca7c5099cef4b07bab24e7c108022051` activated through restart request `call_c3a2df7391874fa9acec0f2f5fad4fea` as `committed_active`. Launcher externalCurrent, selected, activeLaunch, renderer URL and phase running agree; previous is `sha256:3b9bea776faa2f0fe0427721e8d5fe62df2bad39102df52337ecebad951f1445`. Installed `/telebot` conversation search returned `1 / 1` for `Compact-time Tools` and mounted the row immediately after the latest ordinary Init Context entries. Installed `thread/read` returned exactly one original id `b8e08907-87b4-437d-8aee-0bba3ab20370`, preview `57 tool specifications captured at Compact time`, payload length 502,029. Authoritative head `compact-000023.jsonl` contains one canonical typed event and zero ResponseItem/TurnContext title mentions. Electron console had zero errors. All three idle dev checkouts were fast-forwarded to canonical `55ae5d5cc`.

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

- release: `sha256:5a178f00de4cbe5a2927aef14fe67e08834ee876355571884de5e4a963fb00b2`
  source_commit: `8c1b7e7e3ba5af1dba9deaa691f2baf89f3cb381`
  status: installed_effective
  launcher: control revision 320166; current/selected/active agree; previous `sha256:388d80364cd259241ae43b1d6d8b6a323e4932930df47b7a90d6487e6b0fa9f8`; pending selection empty; active phase running; payload PID 55948; app-server PID 55952; last failure empty
  validation: complete Capsule build and copied-manifest verification passed; release app-server and renderer were rebuilt; runtime app and Computer Use helper passed deep/strict signing checks; restart request `call_2186e55b353843b9be5573c8a2499b88` committed active; process paths resolve to the exact artifact; active goal thread/objective remained active and usage advanced.
  included_changes: code-health-41 release/debug cfg boundary, code-health-36 through 40 and all prior installed changes. Code-health-42 through 45 are test-only and require no installed payload behavior.

## Operational Notes

- The complete pre-cleanup progress snapshot is archived at [2026-10-20.md](pm-progress-archive/2026-10-20.md).
- Runtime delivery, Browser/Terminal installed acceptance and the 20-tranche completion audit are complete.
- The 20-tranche performance and code-health program is complete at canonical `2f3f1ecba8c7697dc8311badb19467104a115faa`.
- Browser DevTools used for acceptance is closed. CDP target inspection after cleanup showed only the main renderer and an empty Browser page.
- A scheduled safe disk cleanup on 2026-10-20 released approximately 131 GiB while preserving source, history, current/previous/Seed and referenced candidates.
