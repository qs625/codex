# Round181 realtime unused dependency

2026-11-08; owner_dev_3, branch refactor/round181-realtime-tokio-util,
base e6c43309c plus pure dispatch26b0e3c0c.
Remove only realtime/Cargo.toml direct tokio-util[rt] declaration and matching
Cargo.lock codex-realtime membership. No source/API/wire/workspace-package change.

Python3.11 tomllib screening preserved /tmp/round181-dependency-screen/
{screen.py,candidates.json}:171 manifests,2551 normal/dev/build/target edges,
64 lexical leads. Resolves workspace inheritance/renames/lib names/custom
target roots and literal includes. Not Cargo/macro/platform proof; generated
and nonliteral/external sources require manual inventory.

Chosen edge independently reviewed: six tracked Rust sources and one prompt
template, hidden/non-Rust/macros/reexports/tests/build targets/Bazel checked.
No tokio-util consumer, optional/local feature forwarding, build/init duty.
tokio task/sync duties and injected model-service-api runtime unchanged.
Full archive/exclusions and later Git found no prior complete retention gate
for this edge. Other source-projection/nominal-boundary conclusions not reopened.

PM accepts removing unused standalone rt feature request; not a claim about
final unified features, arbitrary external combinations, download/compile
elimination or runtime speed. tokio-util0.7.18 default=[]; rt requests
tokio/rt,tokio/sync,futures-util. Ten remaining explicit rt requesters and real
CancellationToken consumers retain their duties; not all-combination proof.

Fixed candidate GO and actual two-file/-2 diff PASS before Cargo.
Serial jobs2/incremental0/devdebug0/testdebug0, locked lib check43.10s exit0;
all-target check1m13s exit0. These are compilation, not executed tests or
audio/HTTP/cancellation/recovery/Bazel/cross-platform validation.
Logs /tmp/round181-realtime-{lib,all-targets}.log.
Existing proc-macro-error2 future-incompat warning retained.
Initial free68GiB/debug29G; native target reuse, no hydration.
Debug app-server locked build1m01s exit0, log /tmp/round181-app-server-build.log.
Existing linker __eh_frame warning retained. Final commit review PASS and
diff check PASS. Commit dac14deaf9d5396d2f4f30ac8d706570d237b075 Git merged.
End free67GiB/debug30G; no cache mutation.

Canonical complete frontend/release app-server Capsule producer exit0.
Installed-effective release
sha256:5377262402adcd5808b766ff47de62047eb6623dadbf02e1be05806997af53da;
actual/candidate source3ec6ca9295dd64fd99be0e8d940221466e540076.
Manifests exactly equal including metadata; entrypoint/release authorities and
deep/strict signature PASS. App-server SHA256
60449023a2f519b0b74ae0907c2dec23fddeb10487ad63e06484a9c9cebc64a9.
Control548723, unique Launcher22263→payload43672→app-server43691.
lastDiagnostic null; older same-release shell issue independently retained.

Restart tool aborted at normal handoff; /self resumed. Six full Done persisted
statuses/model/path, rollout SHA256/bytes and all typed event counts exactly
equal before/after. Baseline after all owner/reviewer final followups.
No repeated checks/build/restart needed. Evidence /tmp/morpheus-round181-
{build.log,capsule.json,before.json,after.json,control.json,verification.json};
snapshot/verifier reused round167 helpers with round181 paths.
