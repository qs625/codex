# Metrics helper and required worker cleanup

2026-11-07 installed-effective; ongoing code-health goal remains active.

- dev2 `3e7725f8d36bd90df442b23961936d8f7cafdef9`: metrics-api/src/lib.rs
  only, delete unused record_global_histogram and separator (6 lines).
  Actual histogram trait/OTEL/Noop implementations and global mechanisms preserved.
- dev3 `7e81138376383f3e46d75548821a6fd7f080b7a0`: code_mode_turn_bridge.rs
  only, return required Box directly, remove Some and test expect (3+/4-).
  Production named worker scope, creation, dynamic Drop, Disabled worker and host
  wiring unchanged. No V8/cancellation/yield-wait/state/protocol changes.
- Both fixed reviewers PASS before validation; PM inspected full diffs and used
  Git merges. Final product merge `e0f0478f1411db03b55b79f4cd2baa3abdafe8fa`.

Validation:

- dev2 exact OTEL runtime_metrics_summary_collects_tool_api_and_streaming_metrics:
  1 passed; debug app-server build, hidden symbol inventory and diff check PASS.
  Logs /tmp/dev2-global-histogram-{summary,build}.log.
- dev3 enabled/disabled exec_worker_dispatches_nested_calls: 2 passed; debug
  app-server build, scoped static checks and diff check PASS.
  Logs /tmp/code-mode-worker-contract-validation/.
  RecordingRuntime host dispatch fixtures do not establish live V8 E2E coverage.
- Bazel not run; no performance benefit claimed. Existing linker/future-incompat
  warnings did not block builds. DeepSeek and trace NO-GO paths untouched.

Complete canonical producer frontend/release build and deep/strict signature PASS.
Capsule `sha256:0413fe6595167fd906ac64998058e744b3a3cf6f0b35fc0a28a874e6917001b0`,
manifest source `c5d8f09602efd7921aaebb8eb84b6b73fe7d70fe`.
Full restart resumed /self; control revision 548516, current/selected/directChild
agree, lastDiagnostic absent. Launcher 22263 -> payload 90902 -> app-server 90910.
Installed deep/strict signature and app-server manifest SHA-256 PASS:
`77570d84a92bfebdfa0ccf5f5a499dc3268af803ffdae22213faa3996cef17c6`.

All owner followup rounds completed before baseline capture. Six fixed developer/
reviewer full statuses and task_started/user_message/turn_aborted counts are
exactly unchanged after restart. Snapshots use exact durable thread IDs; historical
duplicate agent_path rows are not assumed unique. No model inputs manufactured.
Evidence: /tmp/morpheus-metrics-worker-{capsule,before,after,control}.json.
