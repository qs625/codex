# Guardian handshake evidence boundaries

2026-11-07 read-only dev3 audit at e567556d0; no code/tests/build/reviewer.
PM accepts NO-GO for production changes based on current insufficient evidence.

Guardian fixture diagnostic /tmp/dev2-guardian-fixture-http-diagnostic.log:
one GET /v1/responses, zero matched POST, TimedOut after99.48s.
No Upgrade/Connection/key headers or response status/flush time, connect typed
error or fallback evidence was recorded. GET is consistent with WS handshake,
but does not dynamically prove it or explain the unique request.

Static chain:
- model_client supports_websockets selects WS; realtime connector timeout defaults
  to15s. responses_websocket_client builds tungstenite GET. Locked tungstenite
  rev9200079 handshake/client.rs248-252 returns Http on complete non101 headers,
  without waiting for EOF/full body.
- responses_websocket_client656-676 preserves Http facts. turn_session717-740
  switches426 immediately to HTTP;401 uses auth recovery;404 maps through
  wire/api_bridge to retryable UnexpectedStatus. Outer turn recovery switches
  transport after active probe or retries>1, retaining cancellation and liveness.
  It cannot preempt a still pending connect before connector timeout.
- Guardian90s deadline covers spawn/setup/wait. Error is retained until matching
  TurnComplete; deadline first causes interrupt/drain (up to5s) then TimedOut.
  This finite assessment budget is independent of model recovery policy.

No claim that GET-only observation is explained by expected budget. Full timely
404 should become typed error quickly; absent actual response/attempt facts,
neither fallback bug nor correct behavior is established.

Future evidence plan, not currently authorized work: local controlled WS server
recording Upgrade facts and response flush/close timing, real client typed errors,
attempt/fallback and POST. Compare normal101, complete404 keepalive,426->valid
HTTP SSE,404->outer fallback success, incomplete headers->timeout/cancel.
Only demonstrated wrong error/timeout/fallback/cancellation justifies a narrow
owner repair. Do not change retry caps, guardian deadline or recovery states
based on a POST-only mock configured with WS-capable provider.

Subsequent HTTP-only fixture rerun also timed out (98.52s) with total0/matched0
requests, /tmp/dev2-guardian-fixture-http-only.log. Thus WS capability mismatch
is not a demonstrated sufficient cause of the guardian failure. Investigation
continues at child spawn/setup/sampling before any mock request; no production
fallback conclusion follows from either run.

Later fixture repair succeeded with real manager/control, retained home and
proper construction/Weak wiring; see guardian-http-regression-fixture.md.
Default AgentControl had a statically certain task permit gate defect.
No need for a WS production patch was established. This does not retroactively
prove the exact first stall of either historical run or full WS liveness.
