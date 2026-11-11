# Round71 adapter and wrapper audit

Base bd2f4d349fc562bb286dcdd9e0446e715ee19313. All three fixed owners
confirmed matching HEAD and tracked clean before/after. Dev1 historical two
untracked assets retained; dev2/dev3 status empty. Skill and exclusions read.
Three limited NO-GO decisions accepted by PM. No source edits, formatting,
Cargo, tests/build/cache or reviewer wake. Tests below are static wiring
evidence, not test PASS. No pending Capsule or restart.

## Transport outgoing message — dev1 NO-GO

app-server-transport/src/outgoing_message.rs owns ConnectionId (13),
OutgoingMessage four typed variants (25–32), response/error wire containers
(35–44), and QueuedOutgoingMessage with optional oneshot completion (47–50).
Only convenience API new (53–58) moves message and sets None. It has one
production caller in transport/mod.rs:224 queue-full overload response and
eight test callers: transport/mod:479, app-server transport_tests:426/470,
remote_control tests:368/845/1101/1127 and client_tracker:472.

app-server transport.rs:143–146 separately preserves supplied completion.
App-server outgoing_message creates all four variants; transport/mod:240
serializes response/error directly and request/notification through Value.
stdio/websocket send completion after serialization/send; in_process:660–735
consumes typed variants and preserves its completion timing. These containers
are real wire/typed boundaries, not unused DTOs. Removing new spreads literals
to nine callers and breaks a public API without retiring any policy.
Response/Error merging or replacing JSONRPC types exceeds scope.

Wired tests include transport/mod inline response/error serialization parity,
overload/request drop and response-wait cases; app-server transport.rs path
module includes slow-connection broadcast and stdio wait tests. Earlier
2026-09-28 app-server PendingServerRequests decomposition and 2026-10-28 direct
serialization/clone optimization are separate completed closures, not reopened.
Before/after authority remains transport wire/queue types, app-server routing.

## Local live writer — dev2 NO-GO

thread-store/src/local/live_writer.rs:196–200 already uniquely converts
io::Error Display to typed Internal message. Five real callers at84/87/99/
112/121 cover record, append flush, persist, flush, shutdown. Removing helper
duplicates the algorithm; public From would broaden the contract unnecessarily.
Resume70–72 preserves operation prefix. Metadata get172–174/upsert183–185
preserve operation and thread ID; sync190–192 warns and succeeds, not propagation.

LocalThreadStore impl mod208–242 connects seven operations; rollout_path also
serves live_rollout_path/load_history. ensure_absent and insert each have two
callers, with early and final locked Entry checks: not redundant race gates.
live_recorder clones before releasing map lock. sync_materialized_rollout_path
is shared by persist/flush/shutdown. LiveThread177–218 observes/applies metadata
only after append succeeds;221–238 preserves pending metadata and discard.
ThreadStore API store48–67 defines distinct append/materialize/durability/
close/discard contracts. Box::pin provides object-safe future adaptation.

Rollout recorder804/822/843/997 owns queue/ack/terminal failure and retry.
Append must record then await flush before metadata; persist/flush succeed
before path sync; shutdown ack then sync then map removal. Current domain
errors are message based, not source-chain preservation. Generic helpers or
operation consolidation risk diagnostic and barrier semantics without deleting
an owner. Preserve current authority partition.

Wired local tests cover lifecycle403, raw append505, shutdown577/613, resume
657/714/772, cwd830/998, discard850, reopen886, duplicates949/969.
Recorder path-linked tests1167/1223/1307 cover filesystem errors and retries;
not claimed exact local five-error string coverage. Historical read/history
code-health-116 excluded writer materialization; guardian regression archive
requires append flush. Neither closure reopened.

## Bedrock provider — dev3 NO-GO

model-service amazon_bedrock/mod117–119 adapts mantle Result<String> to
provider-neutral Result<Option<String>> required by model-service-api
provider_runtime280; TUI app550 really consumes it. Replacing Ok(Some(await?))
with map(Some) is syntax churn, not error/Option retirement. Existing test
references provider_runtime799 and tui/status/tests595 are real consumers.

Private mantle runtime_base_url has three callers mod96/112/118. mantle51/56
resolves auth/region then validates12 supported regions and forms endpoint.
request_setup retains endpoint resolution → provider-info conversion →
resolve_provider_auth, including separate credential sampling. No cache or
sampling reuse authorized. Auth45 builds bearer or SigV4 provider; env token
trim/empty filtering58 and missing-region Fatal67 remain. AWS auth resolution
Fatal prefix and signing AuthError Transient/Build classify different phases.
They are not duplicate wrapping. Trait object is real execution boundary.

Inline tests are wired: mod3 cases, mantle4, auth3. Reading them does not prove
AWS credential E2E or permit dropping classifications/awaits. Keep mantle
endpoint/region, auth credentials/signature/errors, neutral trait Option/Result,
TUI display. No public API/dependency or diagnostic changes. No Azure or wider
model-service rescan.

## Closeout

No code/API/dependency changes; zero implementation delta. Future reopening
requires new concrete consumer/ownership evidence, not syntax equivalence.
No new user preference; stable boundary facts recorded in project understanding.
Existing PM/owner rules suffice. Active audit entry removed on queue compaction.
