# Round136 rollout-trace direct dependency ownership

Dev2 base7f10da566; owner and fixed reviewer limited candidate GO.
History10-28 archive394–411, code-health306 explicitly deferred four source-unused
dependency edges to a separate dependency tranche. Exclusions475–491/486 concern
workflow metadata/discovery/Weak and old reducer chains, not this deferred closure.
No later complete dependency NO-GO found; no reopening trace algorithms/sinks.

Current24 files/21 Rust, no build script/examples/bin/independent test directory,
feature/target dependency sections or generated/link use of four crates. Static
test inventory36 in five connected files, not yet executed. Concrete source,
cfg/tests/README/reexports/BUILD have no direct consumers of codex-code-mode-api,
http,tracing,uuid. README English tracing is not a crate use.
Retain anyhow/protocol/API/serde/json and test pretty_assertions/tempfile.

Mandatory rollout-trace-api retains real code-cell/tool-dispatch code-mode,
inference HeaderMap/HeaderValue, inference/thread Uuid::new_v4 and real logging.
Its workspace sources/defaults/uuid v4 remain. Current matching feature requests
still reachable via that path; no guarantee of all unified workspace features,
external combinations or future feature contract. No runtime allocation,
download or compiled-package reduction claim.

PM authorized exact eight-line deletion in two files: concrete manifest four
direct declarations, and only rollout-trace lock package four dependency entries.
Keep all package/source/version/checksum records, workspace definitions and
API manifest intact. No source/test/schema/state/dependency-owner migration.
Actual diff review required before check/all36 lib tests/app-server debug build.
Bazel generic defs derive dependencies; Bazel not executed.

Actual exact eight-line diff reviewer Final PASS; PM read full committed diff.
Validation incremental0/locked: all-targets check exit0 (3.29s), all36 lib tests
passed/0 failed/ignored/filtered (compile3.25s, execute0.15s); app-server debug
exit0 (18.33s). Check/tests logs no warnings; app linker __eh_frame >16MB and
proc-macro-error2 future-incompat warnings retained. No lock drift or extra edit.
Logs /tmp/round136-dev2-{check,tests,build}.{stdout,stderr}.log; disk.log2s
minimum124642349056 bytes (~116.082GiB), all guards pass.
Reviewed manifest SHA2567aa40dea353895fdf106adfc90e7a0ec03d3a76d89f249d9624047745f7a277d;
lock ef0da5b206f5c43d4e2406f93297dafa2ac16ab38e62eebb3446652be5276fc0.
Fixed reviewer validation closeout Final PASS before owner commit; no open issue.
Owner commit5126555fa2a1cbd101b28840b14216e9864d4408, two-file clean checkout.
PM accepted and Git fast-forward merged; desktop installed-effective through
Round137 complete Capsule, see round137-capsule-delivery.md.
No trace persistence/provider/recovery E2E assertion.
