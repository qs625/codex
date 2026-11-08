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
End free67GiB/debug30G; no cache mutation. Canonical delivery pending.
