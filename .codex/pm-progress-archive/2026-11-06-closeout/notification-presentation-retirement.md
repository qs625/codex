# Retire legacy notification presentation

2026-11-07; fixed dev owner branch refactor/retire-command-notification-presentation,
basef424816c4, commit5084b05dd. PM Git merged after fixed reviewer complete PASS.
Three files,245 pure deletions: presentation120, old tests64, formatting61.

Four notification APIs/class/type/bounds and their only bounded formatter
consumer were test-only. Remove this complete dead chain, plus one old API test
and its exclusive fixture/imports. New production conversation.ts typed
inputFact/inspect ID/chronology/raw history/protocol/producer unchanged.
safeJson/duration/inline preview/unknown guards/live lookup/legacy placeholder
kept. Historical previewBlockText NO-GO reopened only because its sole consumer
was now proven disconnected from production.

Reviewer caller inventory and preserved production path PASS. Then lib129 and
component focused6 PASS (135 total), tsc0/Vite/diff PASS. Exactly one dead API
test retired from previous130. Logs /tmp/retire-notification-{lib-tests,
component-tests,tsc,vite}.log. Renderer old symbols absent; initial all-app search
matched unrelated Android private BoundedText, then corrected TS module scope
passed. No claim of all-language symbol absence, no Android changes.
No new tests/abstraction/schema/Rust/live-model/cache operations.

Complete canonical frontend/release producer PASS, incoming and installed
deep/strict signatures PASS. Release
sha256:27b9f0981ea64c5035f383359d3ab1cd0eb917f5a0d7027ee3aa31829f2e38c3,
sourceaa64bd65f0b8768ec11c7d18703134cac0207eb3.
App-server manifest hash matches unchanged backend:
0c2f7f9047a8209be3e66b993f38625df42a3935dee2b304aae067fe0504275a.
Control548540 current/selected/directChild agree, diagnostic absent.
Launcher22263 -> payload32390 -> app-server32400 use exact artifact.
Restart tool aborted during normal handoff; /self resumed. Six full Done
snapshots and task/input/abort counts exactly match post-receipt baseline.
No rerun needed. Evidence /tmp/morpheus-notification-retirement-{capsule,before,
after,control}.json and /tmp/morpheus-notification-retirement-processes.txt.
