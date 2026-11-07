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

Six-file maximum including deleted source and lock. Exact dependency-edge
deletion, no unrelated lock sorting/generation. No tests existed for unused
helper; do not manufacture mirrors. Existing client-types inline tests,
transport CA targets and model responses_sse inline invalid-input tests are
real wiring; discovery reading is not execution or full parser audit.

Fixed independent complete review before Rust; only target fmt if necessary,
preserve baseline/review any changes. Dev1 exclusive serial CARGO_INCREMENTAL=0:
transport-client/client-types all-targets locked check, actual model-service
SSE focused tests (verify filter/count), app-server debug. Not full lib,
CA/auth/retry revalidation/CLI/schema/release/cache.10GiB low-water stop.
Implementation pending; other owners idle. Existing rules sufficient,
no new user preference.
