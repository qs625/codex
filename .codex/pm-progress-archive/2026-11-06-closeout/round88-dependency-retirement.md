# Round88: three unused direct dependency edges

Commit ca521519e94d08041b31ef11a901d555ba31cd95 merged via Git.
Exactly3 files pure deletion6: feedback manifest login edge,workflow manifest
telemetry/tool API edges,and matching three entries in two lock package arrays.
Normal dependency keys feedback7→6,workflow11→9. Workspace/package definitions,
Bazel/source/API/tests/features text unchanged; no dependencies moved.

Owner/reviewer complete target/cfg/alias/group/glob/hidden/non-Rust inventory:
feedback2 source files,workflow4,inline tests,manifests/BUILD have no consumers.
No build.rs/examples/custom targets/links/proc-macro/registration side effects.
Actual tool crate lib is tool_service_api. Bazel codex_rust_crate derives
all_crate_deps from manifests/lock; no hand-written edge changes.
Full archive/exclusions found no old closure NO-GO; feedback emitter137 and
workflow metadata25 are different source responsibilities, not reopened.

Feedback auth/env tags remain feedback-api/auth-types exports; upload directly
uses Sentry Client/DefaultTransportFactory. Login default features empty, no
model-provider-auth requested. Sentry0.46.1 default transport owns reqwest0.12
blocking/json/native TLS and tokio runtime. No implicit login rustls initializer.
Standalone unused transitive features may narrow; PM accepts this, without
claiming complete feature union equality or live upload/TLS equivalence.
Workflow telemetry remains transitively via thread-service-api; runtime traits/
tool-types/workflow-api and own serde/tokio requirements remain explicit.
No claim unused transitive packages disappear from whole workspace.

Fixed actual final diff reviewer PASS before any Rust; no later changes.
Hand-edited exact lock entries; --locked checks accepted, no metadata refresh.
CARGO_INCREMENTAL=0 sequential:
- cargo check -p codex-feedback --all-targets --locked PASS15.77s.
- cargo check -p codex-workflow --all-targets --locked PASS15.75s.
- cargo build -p app-server --bin app-server --locked debug PASS20.41s.
Manifest codex-rs/Cargo.toml for all commands. No tests/fmt/release/restart.
Compile is not inline test execution,Sentry TLS/upload or workflow recovery E2E.
Existing linker/future-incompat warnings only.
Logs /tmp/round88-dev2-{feedback,workflow,app-server}.log.
Disk19.95→18.95GiB,2s10GiB monitor untriggered,no cache/hydration.
Diff check PASS,owner clean/idle; stable rule recorded,no new preference.

PM elects low-risk pending_capsule_delivery rather than claiming graph changes
are already installed or final release bytes equivalent. Installed remains
4155012e/source da4b78f6f; next complete Capsule will close this gap.

Round89 full build/restart/installed verification closes gap:77cafb3a,
source d209b09e8 includes this graph. Manifest/signature/hash/process checks
PASS and six full Done snapshots unchanged. Installed-effective; see
round89-capsule-delivery.md. Pending cleared.
