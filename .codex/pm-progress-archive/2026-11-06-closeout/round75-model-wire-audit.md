# Round75 model wire boundaries

Base50c79320a704ea72ed0de09cc0d856e5425f4fd1, dev1/dev2 accurate HEAD and
tracked clean, historical assets retained. Skill/full-archive/exclusions
preflight had no exact helper closure match. Prior generic rate_limits work
was account backend/suite, not this header parser. Dev3 idle.

## Diagnostic header algorithms — GO

response_debug_context18–53 and api_bridge187–211 both implement UTF8 header
ownership, x-request-id then x-oai-request-id, STANDARD base64→JSON error.code
string fallback. Bridge also independently owns tracking cf-ray fallback,
active-limit sampling117 and UnexpectedStatus fields146–152.

PM read complete duplicate bodies. Authorized same-crate pub(super) helpers
in private debug module, no root API/dependency additions; bridge drops its
three algorithm copies/imports/unneeded constants. Keep public debug DTO/API,
transport gate, telemetry message sanitization/classification/source/body
handling and every branch sampling point. No eager whole-context extraction.
Empty primary request ID still masks secondary; invalid UTF8 falls back;
missing/base64/JSON/shape/type errors remain None. Tracking cf-ray only remains
bridge-specific, not generic request identity.

Direct consumers include API error context wrapper, provider models endpoint,
model client telemetry/chat/turn/realtime/stream. Existing inline debug tests,
error tests and path-wired api_bridge_tests are real. Need focused ID priority/
invalid/empty, error-code malformed input and429 tracking fallback evidence.
No current test PASS at audit. Fixed review precedes Rust, then focused checks
and app debug on dev1 only. No CLI/full-lib/schema/cache/release.

## Rate-limit parser — limited NO-GO

rate_limits22 default parser is called by all27; all is consumed by real SSE
headers, for_limit56 by default/all plus api_bridge429 active limit selection;
promo174 also real. JSON event131 is used by WebSocket client821. All private
window/credits/scalar/has-data/family/normalization helpers have direct callers.
No duplicate complete parser authority found.

Header input family trim/empty codex/lower/_→- differs from output ID
trim/lower/-→_. Default snapshot leads even for empty headers; BTreeSet orders
extra families, which need data. Discovery recognizes primary-used-percent
suffix only. Finite/zero/window/reset header filtering differs from typed
JSON event projection. Credits needs both bool facts; bool ASCII true/false/
1/0 does not trim. Do not merge those distinct contracts or narrow public
Option solely because current implementation always returns Some.

Five wired inline tests cover default/secondary/name/order/empty, not every
malformed/credits/JSON edge. API bridge path tests wired. Static evidence only,
no execution. SSE/WS publication and bridge429 classification remain owners.

RateLimitError11–19 has no constructors; error150–154 contains From to
ApiError::RateLimit, and wire/mod59 public reexport. This is a separate
unapproved future typed-API retirement lead, not permanent NO-GO. Current
brief preserves typed errors, so no removal in this tranche. PM independently
confirmed exact Rust occurrences. Do not expand classification or alias errors.

## Current status

Dev1 implementation/review/validation pending; dev2 idle. No new user preference.
