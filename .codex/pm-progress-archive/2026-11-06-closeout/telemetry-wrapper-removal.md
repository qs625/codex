# Telemetry closure wrapper removal — 2026-11-07

dev2 `634e5641e3d9fe5b216e4fdfce1bc643cbd842d7`, merge
`3d5675033b20d5bc4a6c011b037f5b6a6abca245`. Two files, 80 pure deletions:
unused API free helper and OTEL concrete log_tool_result_with_tags closure
wrapper plus exclusive imports. Full caller inventory finds definitions only.
Real tool_result_with_tags trait/Noop/adapter/concrete record and success tracing
remain. No event schema/privacy/sampling/error text or recovery changes.
This is deletion of dead fallible-closure wrappers, not an infallible conversion.

Fixed reviewer PASS. codex-otel --test tests suite::runtime_summary 1/1,
suite::otel_export_routing_policy 6/6, debug app-server build, residual/import
searches and diff check pass. No zero-match coverage, new tests or dependencies.
Bazel not run. Logs /tmp/dev2-otel-runtime-summary.log,
/tmp/dev2-otel-export-routing.log and /tmp/dev2-telemetry-app-server-build.log.

Complete canonical producer and deep/strict signature PASS. Release
`sha256:bcd6dce9673cd2e2c85c26e7548b13e5381d5fa959405fd21387c4d073162733`,
source merge above. Control548513, current/selected/directChild agree,
diagnostic absent. Launcher22263 → payload86452 → app-server86484, exact paths.
Installed signature/app-server hash pass:
`954553dc245cd23dc23915eda45361b686cee1ea619c5265f08cefe882c4f9be`.

Done baseline ordering limitation: PM captured before.json, then sent dev2 a
receipt/idle acknowledgement. That legitimate pre-restart turn changes its
task_started14→15 and completed text. Latest task_complete at
2026-11-06T20:40:30.314Z exactly matches current Completed text; new payload starts
20:45:15.721618Z. All six remain Completed, user_message/turn_aborted unchanged,
other five full status/counts exactly unchanged, and none has lifecycle/input/
abort events after new payload start. Do not claim six byte-identical baselines.
Initial assertion detected this expected difference; timestamp attribution
resolved it without another restart or rewriting the baseline.
Evidence `/tmp/morpheus-telemetry-wrapper-{capsule,before,after}.json`.

Files and analytics NO-GO findings preserved in code-health-audit-exclusions.md.
