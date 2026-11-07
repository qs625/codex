# Round77 uncalled transport SSE capability

Base50297d0b8120d5bbf41d3930aa1acdb827c70420, dev1 tracked clean, two
historical assets retained. Full archive exact sse_stream/StreamError/path
preflight found no previous closure audit; unrelated old WebSocket test name
is not a gate. Existing transport dispatch/aggregation/retry/CA/auth work excluded.

## Authorized closure

transport-client/sse.rs48 lines owns unused spawn, eventsource parsing, idle
timeout, String channel forward and terminal error mapping. Only definition/
root reexport exists. Exact Rust/hidden/non-Rust/function-item/alias/package
renames searches find no consumer. rmcp-client uses a distinct external
sse_stream crate Sse/SseStream/Error and local sse_stream_from_body.

client-types StreamError58–73 has only this helper as producer/consumer.
Protocol EventMsg::StreamError/StreamErrorEvent, eventsource EventStreamError
and generic names are distinct. Remove enum/Display/Error and transport
reexport, not actual TransportError or model parser errors.

Remove transport sse module+helper export, exclusive eventsource-stream direct
Cargo edge and matching transport-client Cargo.lock edge. Keep workspace and
model-service dependency/package; real model responses_sse8 and telemetry4/23
use Eventsource/EventStreamError. Futures/Tokio/fmt remain used elsewhere.
Bazel generic crate rules have no explicit helper list/edge to edit.

login auth/default_client glob indirectly exports helper/type; leave glob
itself and login source unchanged. Removal is genuine public source-breaking
including indirect paths. PM accepts internal retirement, cannot prove unknown
external source compatibility. No wrapper/alias/replacement state, performance
claim or production parser/liveness/diagnostic change.

## Review and validation contract

Five actual files including deleted source and lock (brief verbally said six;
the enumerated closure is five, no extra file added). Exact dependency-edge
deletion, no unrelated lock sorting/generation. No tests existed for unused
helper; do not manufacture mirrors. Existing client-types inline tests,
transport CA targets and model responses_sse inline invalid-input tests are
real wiring; discovery reading is not execution or full parser audit.

Fixed independent complete review before Rust; only target fmt if necessary,
preserve baseline/review any changes. Dev1 exclusive serial CARGO_INCREMENTAL=0:
transport-client/client-types all-targets locked check, actual model-service
SSE focused tests (verify filter/count), app-server debug. Not full lib,
CA/auth/retry revalidation/CLI/schema/release/cache.10GiB low-water stop.
Implemented f7a918cfcc0bcf5115ada5b41a396bc8c509acfc, Git merged.
Five-file pure deletion70: Rust68,manifest1,lock1; test0. Full fixed review
PASS before Rust, no post-review code change. Fmt check exit1 reflects only
existing transport-lib alias ordering, independently compared baseline/current
rustfmt stdout. Client-types no format difference; no source formatting or
baseline churn. Not claimed fmt PASS. Diff check PASS.

CARGO_INCREMENTAL=0 locked serial all-targets check transport-client and
transport-client-types PASS (compile only); actual model-service --lib
responses_sse::invalid_model_input_tests --list1test/0benchmarks then1PASS/
217filtered. App-server debug PASS47.20s. Single test covers invalid-request
type without code classification, not network/timeout/recovery E2E. No removed
helper test existed, no mirror recreated; CA tests compiled, not executed.
Existing linker/proc-macro warnings only. No full-lib/CA/auth/CLI/schema/
release/cache. Disk26.46GiB, no10GiB low-water stop. Cargo preserved exact lock.
Logs /tmp/round77-dev1-{fmt,transport-check,types-check,sse-list,sse,app-debug}.log.
Tracked clean, historical assets retained, Cargo released, other owners idle.
Stable fact recorded, existing rules sufficient, no new preference.
Low-risk pending complete Capsule; actual installed a26da400/sourcec77545adc,
not yet this source change.

Subsequent round78 complete Capsule/restart installed this retirement:
release45c43ac5/source179dee2fe, exact manifest/signature/hash/entrypoint/
process chain PASS, six full Done snapshots unchanged. Above pending statement
is historical, now closed. Complete evidence in round78-transport-retry.md.
