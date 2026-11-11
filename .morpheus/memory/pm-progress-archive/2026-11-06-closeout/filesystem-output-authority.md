# Filesystem output authority

2026-11-07; dev2 branch refactor/filesystem-output-authority, base732cf79d8,
commit68b9a507cd336a815c5f89e48ef4253c6e5d632a, merge2acdbac8c.
Fixed reviewer complete PASS before Cargo. PM inspected all six files.
48+/84- including two meaningful wire contract tests in existing test module.

FileMetadata/ReadDirectoryEntry now owned by file-system with original exec
wire serde/camelCase. exec-server-protocol retains old public names as aliases.
Server handler/helper/remote/sandboxed move original values/Vec directly,
deleting both duplicate definitions and four complete conversion paths.
Field order/i64/symlink/directory order, envelopes, errors, async and sandbox
gates unchanged. No manifest/lock/schema/app-server wire changes.
std/Tokio implementations and true copy/error boundaries remain separate.
Round15 frontend/model/local-filesystem NO-GO evidence retained in exclusions.

Review then protocol JSON2, exec-server filesystem47 and app-server fs15 PASS:
64 total. Debug app-server PASS; diff/scope/definition checks PASS.
Logs /tmp/dev2-filesystem-{protocol,exec,app-fs-retry,build}.log.
Initial app-server fs compilation failed exit101 with real LLVM ENOSPC, before
any tests; raw /tmp/dev2-filesystem-app-fs.log retained. Same command retried,
previous49 successful tests not repeated.
Capacity: initial2.5GiB; PM removed only idle tracked-clean dev3 exact
target/debug/incremental (5.1G apparent), free6.1GiB. Subsequent compilation
exhausted space (owner118MiB, PM215MiB). PM removed only idle tracked-clean
dev exact target/debug/incremental (19G apparent), free15GiB; after validation12GiB.
No whole target/deps/source/user asset deletion or profile change.

Limitations: nominal identity unification is intended inside workspace;
unknown external consumer nominal identity/trait coherence/type_name
compatibility not promised. Tests cover local/remote metadata/directory/missing/
symlink; sandbox read/write tests do not prove dedicated metadata/directory
helper dynamic coverage. No Linux/Windows/Bazel/performance claim.
Existing linker/proc-macro warnings retained.

Installed-effective complete canonical frontend/release producer PASS.
Release sha256:58ee0a6d419799d64fdcc3787e0054cd6f7daeb42ecd279b8cfb13f2ff4981c5,
source a11e627c3026747b4462be80cb29b0da9c938b06.
Incoming and installed deep/strict signature PASS. app-server manifest hash:
f7669a32f6d7967471a40157a6c0b43046c3c1f610197cc14f0f5fd3118e427c.
Control548534 current/selected/directChild agree; diagnostic absent.
Launcher22263 -> payload26480 -> app-server26535 use exact new artifact.
Restart tool aborted at normal process handoff; /self resumed. Six full Done
developer/reviewer snapshots and task/input/abort counts equal post-receipt
baseline exactly. No necessary test reruns after restart.
Evidence /tmp/morpheus-filesystem-authority-{capsule,before,after,control}.json
and /tmp/morpheus-filesystem-authority-processes.txt.
