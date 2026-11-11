# Restore guardian real HTTP error regression

2026-11-07 dev2 `84acb7625347539a0c1c25028a1dbcf670c2888b`,
base67586f46a, test/guardian-response-error-fixture. PM inspected complete diff,
accepted evidence and Git merged. Three test files, 54 insertions/26 deletions;
no production changes, Capsule/restart not required.

Original test failed at Arc::get_mut(session), before review. Existing self/turn
Weak references invalidate its post-construction mutation assumption. Repair:

- Configure existing real builder before session/model/provider creation.
- Target owns TempDir through test end; assert home/cwd exist.
- HTTP400 POST mock uses explicit HTTP-only provider; same Test API Key.
- Locally initialize turn self Weak.
- Retain real ThreadService and inject its AgentControl into existing helper.
  Default control's empty manager Weak cannot acquire task restart permit;
  production gate stays intact. Target checks/drops permit before review.
- Helper accepts optional control; 13 old callers pass None, target passes Some.
  One mechanical caller migration is in context_and_history.rs; prior merged
  real exec permission regression remains intact.
- All original Denied/exact warning/rationale/non-generic/review-id-not-target-id/
  final rejection assertions remain. single_request proves one matched POST.

Manager's canonical OpenAI metadata supplies control ownership only; actual
review provider uses HTTP-only config through original real factories. No claim
that manager and review metadata are identical. No make_mut, fake evaluator,
production gate bypass, new dependency or retry/timeout change.

Final fixed reviewer complete PASS, including corrected cross-include inventory.
After PASS five exact tests actually ran and passed:

1. guardian_review_surfaces_responses_api_errors_in_rejection_reason: 1 PASS,
   3.33s, POST /v1/responses, all original error/rationale assertions reached.
2. cancelled_guardian_review_emits_terminal_abort_without_warning: 1 PASS.
3. guardian_timeout_message_distinguishes_timeout_from_policy_denial: 1 PASS.
4. codex_backend_turn_configs_omit_unsupported_hosted_tools: 1 PASS.
5. api_key_backend_keeps_supported_hosted_tools: 1 PASS.

Logs /tmp/dev2-guardian-fixture-{live-control,cancel,timeout,hosted-codex,hosted-apikey}.log.
Debug app-server42.69s and diff/caller inventory PASS;
/tmp/dev2-guardian-fixture-build.log. Existing linker/future-incompat warnings
retained. Checkout clean on delivery. No full guardian suite or WS coverage claim.

Historical evidence is retained as FAILED, not overwritten:
/tmp/dev2-guardian-rejection.log original ownership panic;
/tmp/dev2-guardian-fixture-{target,http-diagnostic,http-only,retained-home,child-stages}.log
five TimedOut runs before final fixture prerequisites restored. Observed GET1
could be startup prewarm; HTTP-only runs had HTTP0, last diagnostic saw persisted
child1. Neither proves the first live await that stalled each old run.
Static default-control gate defect plus final passing real path are established;
no claim of dynamically reconstructing every prior timeout.

All temporary HTTP failure/ThreadStore diagnosis code removed; no scoped/global
tracing added. Writer correction: successful live_writer append awaits flush;
failure handling and incomplete spawn still limit conclusions from missing
persisted boundaries. SessionConfigured is never persisted, Error Extended-only.
Earlier broad asynchronous-writer explanation was insufficient.

Independent handshake audit remains evidence-limited; see guardian-handshake-audit.md.
This HTTP-only fixture does not prove or repair WS fallback/liveness.
