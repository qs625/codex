# Round182 tool API unused serde dependency

Owner_dev_3, base da8bf54ab plus pure dispatch9cf0ac571.
From retained alias-aware Round181 candidate table, independently inventory
tool-service-api's three Rust sources, tests, macros/derives, hidden/non-Rust
files, target/build/include/feature/init responsibilities and full history.
No direct serde consumer or prior complete retention gate found.
Candidate fixed reviewer GO, actual two-file/-2 diff review before Cargo.

Delete only tool-service-api/Cargo.toml serde[derive] normal edge and matching
lock package membership. Keep serde_json::Value and nominal public DTO
reexports; lower tool-types/protocol/thread-service-api retain real derives.
No source/API/wire changes. No tracked Bazel target for this crate found;
do not assume default derived deps or claim Bazel validation.

PM accepts removal of unused direct default/std+derive request, not final
unified/external feature equivalence, package elimination or runtime gains.
serde1.0.228 default=[std],derive=[serde_derive]; packages/workspace declarations
and all other edges remain. Round57 hook migration is history, not proof it
directly removed this edge's last consumer.

Commit ff777f13ee7b3e04266619fc661357d7895acf83 Git merged.
Actual/final independent review and diff check PASS. Serial jobs2/incremental0/
devdebug0/testdebug0 locked lib check13.29s,all-target check1.37s,app-server
debug38.65s, all exit0. Logs /tmp/round182-tool-api-{lib,all-targets}.log
and /tmp/round182-app-server-build.log. Check logs no warnings; debug existing
ld __eh_frame/proc-macro-error2 future-incompat warnings only.
No tests executed: compilation is not serde roundtrip/dispatch recovery E2E.
Free66→65GiB/debug30→31G, native target reused without hydration/clean.
Owner/reviewer final followups complete before six Done baseline.

Complete canonical frontend/release app-server Capsule producer exit0.
Installed-effective release
sha256:a9999162538a27bb35516631bec7d42e25206343ac1ee19e80f872513a05a7c7,
candidate/actual source529e19280fb7d254e747b9c3a9dd4ec80de0c9c8.
Manifests exactly equal including metadata; release/entrypoint/deep-strict
signature PASS. App-server SHA256
5b8275ca08e4457b080142d7e6308cced62c79c41d3acff32fcaf558b56f161c.
Control548726, unique Launcher22263→payload46320→app-server46386.
lastDiagnostic null; old same-release shell issue remains independently blocked.

Restart tool aborted at normal handoff; /self resumed. Six Done statuses,
model/path, complete rollout SHA256/bytes and all typed event counts exactly
equal before/after. No repeated checks or further restart needed.
Evidence /tmp/morpheus-round182-{build.log,capsule.json,before.json,after.json,
control.json,verification.json}; reused round167 snapshot/verifier with
round182 paths. Progress compacted and idle devs synced after docs closeout.
