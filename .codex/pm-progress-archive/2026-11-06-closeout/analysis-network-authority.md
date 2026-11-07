# Analysis counters and network amendment authority

2026-11-07; fixed owners based oneabe4e066, independent fixed reviewer complete
PASS before validation; PM inspected diffs and Git merged. Four files net50
lines removed. No policy/schema/persistence/state-machine changes.

- dev7001ef335 / mergea3cf43c83: three files2+/28-. Retire unused global
  monitors.eventCount/output/method and ChangedFileSummary.updateCount accumulator.
  Remove only dead-field assertions/fixtures; all test items retained.
  Single monitor attribution, displayed count domain, total/sections/eventsByTool,
  file lastSeenOrder/kind/path/dedup and runtime/schedule guards unchanged.
- dev2 218ad9680 / mergef973cbb89: network_policy.rs only34+/58-.
  API type/function now reexport at old service paths; delete exact duplicate
  DTO and protocol/action/justification mapping. API/production caller and
  network_approval_context_from_payload byte-identical. Host validation, semaphore,
  network effects, persistence/error/await order unchanged. Nominal unification
  intended; external trait coherence/type_name compatibility unknown.

Validation: frontend owning37/RightPanel4, tsc0/Vite PASS. Approval module4
includes one test exercising8 protocol/action combinations with explicit host
different from amendment/context host. Permissions host exact tests1+1 PASS:
total47 actual tests, not counting matrix cases as separate tests.
Debug app-server retry PASS; diff/scope checks PASS.
Logs /tmp/analysis-dead-counters-{owning,rightpanel,tsc,vite}.log and
/tmp/dev2-network-amendment-{module,host-match,host-reject,build-retry}.log.
No existing direct thread-service network persistence test found; dynamic
persistence gap retained, compilation only proves production caller compiles.
Explicit-host mapping test does not replace host authorization gate.

Capacity: review complete, Cargo held at2.9GiB. PM removed only idle tracked-clean
dev3 exact target/debug/incremental (4.5G apparent), free6.1GiB. Six tests PASS,
debug final linker then hit ENOSPC. Raw /tmp/dev2-network-amendment-build.log
retained. PM removed only dev2 exact incremental (18G apparent), free757MiB→14GiB;
same debug command retried, six tests not rerun. No source/user/deps/whole-target
deletion. Existing warnings retained; no Bazel/performance claim.

Complete canonical frontend/release producer and incoming/installed deep-strict
signature PASS. Release
sha256:5ec167a61eabbc27e074f7eecee2f03b90da8f75aa2829a026d4c812b67fbe66,
source310924771f12267a47b4e04749e7663c002f5f8a.
Manifest app-server hash matches:
cc43e97d572bc5f51edb6dea556ef9c64761570086fe40845a1376dace9cf653.
Control548546 current/selected/directChild agree, diagnostic absent.
Launcher22263 -> payload39765 -> app-server39773 use exact artifact.
Restart tool aborted at normal handoff; /self resumed. Six full Done snapshots
and task/input/abort counts match post-receipt baseline exactly; no rerun needed.
Evidence /tmp/morpheus-analysis-network-{capsule,before,after,control}.json and
/tmp/morpheus-analysis-network-processes.txt.
