# Round78 transport retry — limited NO-GO

Basedf02b3db3fb9434472df7e7874fd9e0b77d2c9f9. Dev1 matching HEAD/clean,
historical two assets retained. Skill/full archive preflight no exact closure
match. No edit/fmt/Cargo/cache/reviewer; round77 SSE/round74 utils not reopened.

retry.rs9 backoff and20 run_with_retry; client-types246 RetryPolicy/253 RetryOn/
260 should_retry; transport root reexports and login glob remain live.
run_with_retry callers model provider_models_endpoint159 and
transport_telemetry161; latter endpoint_session91/128. RetryConfig::to_policy
provider_transport101 has three real callers, maps five fields without parallel
policy. backoff used by retry loop38 and realtime sideband connect661.

Loop0..=max_attempts rebuilds request before op with stable ordinal, returns
success/original nonretry error, sleeps only qualifying error. should_retry
checks max first then429/5xx/transport flags; RetryLimit/Build false.
backoff0 returns base, remaining saturating arithmetic/jitter unchanged.
Bounded transport attempts do not define upper durable recovery termination.
Telemetry wrapper on_send_started→send→result duration is distinct from
models sampling. Cancellation remains future/drop, no spawn added.

No independent obsolete owner; deletion relocates live responsibilities.
No generic wrapper, public break, cap/jitter/classification change justified.
Retry helper no dedicated tests; existing types body/compression, endpoint
capability/auth and WS mocks are wired but not evidence of retry contract.
No current test PASS or whole retry-state-machine/bug proof. New retry behavior
work needs its own explicit matrix, not refactor camouflage.

No new stable architecture fact/preference beyond existing owner invariants.
PM accepts NO-GO and compacts audit entry. Round77 delivery proceeds with
previous locked checks/focused test/debug evidence; no repeat source testing.

## Round77 complete installed delivery

Full canonical frontend/release backend producer source
179dee2fe528db25fc7cef0dff1ee8246691adae, release
sha256:45c43ac572d505c49af3ed6821ad2522b3ea2f64d54a496018f4966bf82ffdc6.
Actual/candidate manifest fully equal including source; deep strict signature,
entrypoint and app-server hash PASS:
2f34ab2dc27e475c3e9fd38764c0411e03eeed3804b3eef7de64a2af7418f949.
One restart request interrupted tool return, persisted identity proves switch.
Control548623 selected==externalCurrent==directChild release;
MorpheusLauncher22263 → payload24746 → app-server24757, exact artifact paths.
No lastDiagnostic; new-release success does not fix separate same-release issue.

Six full Done snapshots strictly equal after all owner followups/clean ff:
task_started162/45/184/71/166/62, user1/1/1/1/3/1, abort all0. /self resumed.
No source rerun needed. Evidence /tmp/morpheus-round78-{build.log,capsule.json,
before.json,after.json,control.json,processes.txt,verification.json}.
No hydrate/cache work; historical assets retained. Completed delivery entry
removed from active queue, existing rules sufficient, no new preference.
