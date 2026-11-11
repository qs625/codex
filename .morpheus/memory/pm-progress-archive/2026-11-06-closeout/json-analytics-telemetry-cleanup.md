# JSON, analytics facts and telemetry cleanup

2026-11-07. Three fixed owners based on4e3c7d4d5; independent fixed reviewers
complete PASS before validation. PM inspected target diffs and Git merged each.
Six product/test files net346 lines removed.

- dev0e942b94f / merge6e3098771: conversationFormatting.ts 1+/12-.
  Existing safeJson owns string passthrough/pretty JSON/catch String fallback;
  duplicate private formatUnknownValue retired. Filtering/order/lazy timing,
  undefined result and fallback throwing behavior unchanged. No new tests.
- dev2 2b0db1cc5 / merge104d9bc42: analytics facts.rs/api_sink.rs and existing
  client_tests.rs,58+/369-. Reexport16 exact API facts, remove16 From impls and
  intermediate skills/apps Vec maps. Public concrete paths/derive/serde retained.
  build_track_events_context unchanged. Guardian mapping, other enums, queue,
  reducer/events/schema/time/auth/HTTP behavior unchanged.
  New test traverses real API→sink→queue→reducer→JSON and checks one queued fact.
- dev3 6524c4142 / mergea6395749d: model-service client mod/telemetry only,
  2+/26-. SSE/WS API types already reexport session-telemetry-api definitions;
  pass original Option borrow and duration directly, retire two clone helpers.
  Original synchronous call position/count and parser/error/OTEL boundaries kept.

Validation: frontend conversation/tool130 PASS, tsc0/Vite PASS; analytics71 PASS
including new bridge regression; SSE E2E9/WS9/OTEL summary1/export-routing1 PASS.
Total221 tests; both backend debug app-server builds and diff/symbol checks PASS.
Logs /tmp/conversation-json-authority-{tests,tsc,vite}.log,
/tmp/dev2-analytics-facts-{tests,build}.log,
/tmp/telemetry-identity-{sse,ws,otel-summary,otel-error,build}.log.
No ENOSPC/cache deletion this round. Existing warnings retained.

Coverage limits: analytics bridge is representative subagent path, not each
fact individually. No recorded SessionTelemetry adapter test; reviewer accepted
same nominal type and direct synchronous forwarding as structural equivalence.
Transport tests cover parsing/events/errors; OTEL summary direct sink timing,
WS request error observability is adjacent output, not on_ws_event error direct
coverage. No provider dynamic integration/Bazel/performance claim. Analytics
nominal identity unification intended in workspace; external type_name/trait
coherence compatibility unknown. No schema/persistence migrations.

Complete canonical frontend/release producer PASS, source
55896a4ffd2509606c4812402c10b74f3de0f8af; release
sha256:071353ec36ce8cf03a5334636559423655fcf497da390a7b34ad3d9ad1a39e8e.
Incoming/installed deep-strict signatures PASS, manifest app-server hash PASS:
0c2f7f9047a8209be3e66b993f38625df42a3935dee2b304aae067fe0504275a.
Control548537 current/selected/directChild agree, diagnostic absent.
Launcher22263 -> payload30823 -> app-server30834 use exact artifact.
Restart tool aborted at normal process handoff; /self resumed. Six full Done
snapshots and task/input/abort counts match post-final-receipt baseline exactly.
Evidence /tmp/morpheus-json-analytics-telemetry-{capsule,before,after,control}.json
and /tmp/morpheus-json-analytics-telemetry-processes.txt. No rerun needed.
