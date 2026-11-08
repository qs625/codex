# Round185 command API dependency batch

Owner_dev_3, baseline07604ee75 plus pure dispatch01abe775f.
Retire only command-service-api direct file-system/hooks-api/session-telemetry-api
manifest edges and matching lock memberships: two files/six deletions.
Six Rust sources/macros/includes/hidden files/targets/build/test roots/features/
init inventoried; no direct consumers. No optional/local feature forwarding.
No tracked Bazel target found; do not claim derived deps or Bazel validation.

FS duties remain in thread-service-api FileSystemSandboxContext and
exec-server-api ExecutorFileSystem; hooks typed decisions remain in actual
command/approval/hook-runtime owners. This crate's HookToolName is from
thread-service-api, not hooks-api. SharedSessionTelemetry remains in
thread-service-api and session initialization/factory. All mandatory real
edges/source/public nominal reexports/API/wire retained.

Full exclusions/archive/later Git found no complete retention gate for these
three edges. Old output-truncation601b7d1d80 retirement is a different edge;
command/exec/hooks/FS cancellation behavior retained, not re-audited wholesale.
PM accepts unused default request narrowing, not full external/global feature
equivalence, package elimination or runtime gains. R184 sandbox404 not retried.
Fixed candidate GO and actual review before Cargo.
Fixed final commit review and diff check PASS.
Commit568bc04cc2ccae4268a065738ce26920bbaaf3a3 Git merged.
Serial jobs2/incremental0/devdebug0/testdebug0 locked lib check2.16s,
all-target check1.40s,app-server debug44.91s,all exit0.
Logs /tmp/round185-command-api-{lib,all-targets}.log and
/tmp/round185-app-server-build.log. Checks no warnings; existing linker
__eh_frame/proc-macro-error2 warnings retained in build.
No tests executed, not FS I/O/hooks/telemetry/cancellation recovery E2E.
Free61→60GiB/debug33→34G, native reuse/no cache mutation.
Final owner/reviewer followups Done before six Done baseline.

Complete canonical frontend/release app-server Capsule producer exit0.
Installed-effective release
sha256:5d441d40e2432f1462c6e11b6123b2c21b4f703a50dbb55e45615dab061b05b3;
candidate/actual source87e1ce33c2bf9a192eb9861b240a4f1eb25c364b.
Manifests exactly equal including metadata; entrypoint/release authorities and
deep/strict signature PASS. App-server SHA256
74d84de887ca4184720dc6ef76bfde60cbf0289b1d52097eeaaca025181bc3d4.
Control548735; unique Launcher22263→payload59232→app-server59404.
lastDiagnostic null; old same-release shell issue independently retained.

Restart tool aborted at normal handoff; /self resumed. Six Done full persisted
statuses/model/path, rollout SHA256/bytes and all typed counts exactly equal
before/after. No repeat checks/build/restart needed.
R184 sandbox prerequisite404 remains failed, not repaired by this delivery.
Evidence /tmp/morpheus-round185-{build.log,capsule.json,before.json,after.json,
control.json,verification.json}; reused round167 snapshot/verifier with R185 paths.
Progress compacted; idle devs synchronized after final docs closeout.
