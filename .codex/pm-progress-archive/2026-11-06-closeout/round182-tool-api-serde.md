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
Owner/reviewer final followups complete; canonical delivery pending.
