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
