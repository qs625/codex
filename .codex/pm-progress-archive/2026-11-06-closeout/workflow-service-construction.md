# Workflow service construction cleanup — 2026-11-07

dev3 `db93f1051c1daf4d10941286a5d5b607c5ab987d`, canonical merge
`2c52f5ee98794c1d3e01327cdbeb78283935d043`. Only workflow/src/service.rs:
3 additions/27 deletions, net -24. Remove unused with_run_manager and
with_run_controller constructors and an accessor that only returned
Ok(self.thread_runtime.clone()). Start/resume/abort clone Weak directly.
All actual constructor callers use new; actual WorkflowRunManager persistence,
bridge upgrade typed unsupported and progress best-effort upgrade remain intact.
No schema/discovery/wait/recovery changes or new abstractions.

Fixed reviewer PASS. service::tests 7/7, Node runner/FakeBridge test 1/1, debug
app-server build, residual search and diff check PASS. Node v26.12.1 subprocess
test verifies binding, spawn/followup/wait RPC order and returned output without
network; it is not live-agent end-to-end recovery evidence. No new tests.
Raw logs `/tmp/workflow-service-construction-validation/`.

Full canonical producer and deep/strict signature PASS. Installed release:
`sha256:b0a23c8793f8b85ff9f5b1cd1e081f493142cbe9c247137f6993d4a4a8dbc937`,
source canonical merge above. Control548504, current/selected/directChild agree,
lastDiagnostic absent. Launcher22263 → payload78118 → app-server78126 at expected
artifact paths. Installed signature and manifest app-server hash pass:
`e1f2cb9af7308a78f6c8287847f3f7313b218c75c6ba4640a586a0dc2fa8a39f`.
Six Done full statuses and task_started/user_message/turn_aborted counts unchanged.
Evidence `/tmp/morpheus-workflow-api-{capsule,before,after}.json`.

Skills parallel audit NO-GO is recorded in code-health-audit-exclusions.md.
