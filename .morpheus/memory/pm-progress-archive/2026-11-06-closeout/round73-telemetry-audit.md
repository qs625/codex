# Round73 adjacent telemetry audit

Base238a802e807a29bf08747ca4be5badd4175635ec. Three fixed owners verified
matching HEAD and tracked clean; historical assets retained. Skill/exclusions
first, no edits/format/Cargo/cache/reviewer during audit. All limited NO-GO.
Static tests below are wiring evidence, not current PASS.

## Metrics — historical stop, zero new candidates

Exclusions200–211 round9 and rounds51/67 already preserve global counter/
duration/timer, RuntimeMetricsSummary merge/is_empty/responses_api_summary,
MetricsSink histogram, OnceLock and bounded originator. Uncalled global histogram
helper was previously retired in3e7725f8d. Round72 retained ToolDecisionSource.
Current direct references corroborate retention: registry/process_exec/plugin/
rollout counters, MCP/Windows durations, rollout timer, TUI summary, OTEL install/
sink and provider Statsig settings. Not a new full metrics/OTEL/Windows audit.
Corrected anchors: RuntimeMetricTotals94/is_empty100/merge104;
RuntimeMetricsSummary111/is_empty128/merge144; bounded_originator205;
MetricsSink219. No new retirement evidence. Historical test PASS not rerun.

## SSE completed success/failure — new limited NO-GO

API257/259–266 and disabled416/418; OTEL adapter271–291; concrete697–735.
Success carries five token facts with optional cached/reasoning, failure full
Display error. Same codex.sse_event/response.completed classification does not
make payloads identical. Both use log+trace; no rename for see_event typo.

Model-service client/stream155–163 records successful Completed only with
usage Some, before record_completed and response/channel publication.
Error205–228 retains probe/debug/request context, map_api_error, inference
trace failure, failed telemetry222, error publish223 and provider_failure227.
Real entry stream43/63 is used by chat_completions86/turn_session566/832.
No uncalled method or redundant complete algorithm. Keep model classification/
timing, API dependency isolation, disabled fallback and OTEL field authority.
Display-to-String adapter alone is insufficient retirement benefit.

Stream inline guard tests do not cover these callbacks. OTEL suite is wired;
runtime_summary log_sse_event covers independent poll statistics. No exact
method test consumers found. Future changes need Completed usage Some/None,
precise token/error fields and callback-vs-publication timing, not guard/poll
tests as substitutes. No whole-trait/OTEL audit claim.

## Analytics — limited NO-GO

Independent API entries have real consumers: build_track_events_context38
thread session/turn/skills/hooks; GuardianReviewTrackContext new331 approval/
thread review; event_params353 concrete api_sink36; without_session417 real
failure paths; from_session436 guardian review_session711; disabled495 session
bootstrap443; from_sink501 concrete api_sink11, app-server injection450.
Ten track methods have real thread callers and concrete api_sink16–74 impls.
now_unix_seconds560 serves compact1153/1180, millis567 constructor348.
No tool_decision-like zero-consumer chain.

Shared16 DTOs/scalar exclusions819 not reopened, no queue/reducer/sampling/UI
expansion. Wired client_tests90 API→sink→queue→reducer representative test
was not run and is not ten-sink/guardian complete coverage.

## Delivery

No round73 source delta. Round72 remains pending complete canonical Capsule;
its two-lib check,7 focused tests and app debug already passed. No repeat needed.
No new preference; existing stable rules sufficient. Audit entry compacted.

## Complete installed delivery of round72

Canonical producer built frontend and release backend from
5def8498fe6f1e46de0f1dc4aed1b00c48196702. Candidate and actual manifest
fully equal, including source; release
sha256:c55b2bae8afb35589554f116871927722ac6bc3b1b867fbde5296f06e304bff0.
Pre/post deep strict signature, entrypoint and app-server hash pass:
2b54bbb7b2636b14a0f8b24d72cf778ab150925baa425602294d6348818d3bea.

One restart request was interrupted by actual restart; persisted state proves
activation. Control548617 selected==externalCurrent==directChild release.
MorpheusLauncher22263 → payload14034 → app-server14045, selected artifact paths.
No lastDiagnostic after new-release switch; same-release stable-shell issue
remains separately blocked, not fixed by this delivery.

Fresh six full Done snapshots strictly equal: task_started154/42/178/70/164/62,
user1/1/1/1/3/1, abort all0. Baseline followed all owner followups and direct
checkout ff; no wake after baseline. /self resumed. Existing source tests not
rerun. Evidence /tmp/morpheus-round73-{build.log,capsule.json,before.json,
after.json,control.json,processes.txt,verification.json}. No cache hydration.
All three devs tracked clean, historical untracked retained. Completed delivery
entry compacted from active queue.
