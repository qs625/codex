# Round188 transport unused test dependency

Dev3 baseline03462f5d0; e488ee4639a0305cb3d6f3463e2189fb93a1e4ac Git merged.
Strict two files +0/-2: app-server-transport dev transport-client request and
matching lock membership. No source/API/BUILD/workspace/other edge changes.
Cargo/BUILD/16rs complete inventory: 76 live attrs, no direct consumer,
macro/include/generated/build/custom target/feature/init requirement.
Remote enrollment retains login HTTP client/SharedAuthProvider, websocket retains
AuthManager/UnauthorizedRecovery/tokio-tungstenite and explicit rustls provider.
Login normal and dev thread-service mandatory transport-client edges stay.
Accept unused dev default request narrowing, not feature disappearance, global/
external combinations equality, fewer packages/downloads or performance.
Full archive/exclusions/history retained ConnectionId/outgoing/startup contracts;
no prior complete NO-GO for this edge. 84780e92c0 introduced edge, not proof of
unused causality. Bazel normal/normal_dev derived targets remain, static only.

Fixed candidate GO → actual PASS before Cargo → final commit PASS; all Done.
Serial jobs2/incremental0/devdebug0/testdebug0 locked lib/alltargets/app debug
exit0; wrapper wall30.47/53.97/2.94s versus Cargo30.38/53.83/2.85s.
PM read exact diff, native results and build log.
Evidence /tmp/round188-transport-dev-dependency/{results.json,lib.log,
alltargets.log,app-debug.log}. Checks no warnings; app retained linker
__eh_frame>16MB compact-unwind and proc-macro-error2 future-incompat warnings.
RAM36GiB, disk55→55GiB free, memory-pressure free69→69%; no guard triggered.
No cache/hydration/clean/release/sandbox retry/new checkout/test execution.
Lib validates normal root only; alltargets compiles dev graph, not 76 executed
tests or TLS/network/cancel/recovery E2E/Bazel/cross-platform validation.

Low-risk dev-only edge accepted for batch delivery. Pending Capsule delivery:
installed release df0e6da5/sourcef03ef12f1 remains R187, excluding this graph.
No installed-effective or installed-content-equivalent claim.

R190 closes this historical pending boundary: complete build/restart verified
installed-content-equivalent, actual source unchanged. See round190-dev-batch-delivery.md.
