# Retire unused panel projections

2026-11-07; fixed dev owner branch refactor/retire-unused-panel-projections,
base1126b25f3, commit7f74190cb. Independent fixed reviewer complete PASS,
PM inspected complete diff and Git merged. Four files,41 pure deletions.

Remove context analysis always-empty toolBreakdown output, exclusive DTO and
three constructor writes/old assertions. Backend raw toolBreakdown and
TOOL_BREAKDOWN_ORDER still drive categories. Budget/skills/fallback/trend kept.
Remove panel-global workflow timeline, exclusive records storage/method/output,
and one test of this unused output. Per-run timeline sorting/limit10, active
selection/graph/status unchanged. No RightPanel/UI/schema/persistence changes.

After review owning contextUsage/threadAnalysis/workflowProgress56 and
RightPanel focused5 PASS (61 total); tsc0/Vite/diff/exact scope PASS.
Logs /tmp/retire-panel-{owning-tests,rightpanel-tests,tsc,vite}.log.
Precise dead-output absence plus raw breakdown/per-run preservation checked;
no incorrect global same-name absence claim. One test and three assertions
retired, no mirrored new tests, Rust/live model/cache operations.

Complete canonical frontend/release producer PASS; incoming/installed
deep-strict signature PASS. Release
sha256:21fb37fb8db7a1c77d67378d8c68f41b5263d67e1cf9e0b6656dfa0c34c8855d,
sourcead0ec76163cebefd18a06e1af80167441c224711.
Unchanged backend manifest hash matches:
0c2f7f9047a8209be3e66b993f38625df42a3935dee2b304aae067fe0504275a.
Control548543 current/selected/directChild agree, diagnostic absent.
Launcher22263 -> payload36945 -> app-server36955 use exact new artifact.
Restart tool aborted during normal handoff; /self resumed. Six full Done
snapshots and task/input/abort counts match post-receipt baseline exactly.
No rerun necessary. Evidence /tmp/morpheus-panel-projection-{capsule,before,
after,control}.json and /tmp/morpheus-panel-projection-processes.txt.
