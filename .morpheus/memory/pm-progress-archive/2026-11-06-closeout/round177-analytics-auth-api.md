# Round177: analytics auth API dependency

Fixed dev1 commitcc5941bca3b0a81451785ae3c7a3899a18d8347b, ff merged.
Three files +9/-3: analytics manifest and its lock dependency edge now name
model-service-api instead of concrete model-service; sole client header consumer
calls existing API snapshot adapter directly. No new helper/type/public API.

Before concrete wrapper only delegated API helper(&auth.request_auth_snapshot()).
After original headers argument uses local block: construct snapshot once,
construct provider via same canonical helper, drop snapshot at block exit,
then to_auth_headers; provider remains outer statement temporary.
Avoid bare inline borrowed snapshot whose lifetime could extend across send await.
Keep empty/auth gates, batching, create_client/post/timeout ordering, Content-Type/
JSON/send, status/body/transport WARN and source behavior. Concrete public wrapper/
reexport and real chatgpt caller retained. Login still owns snapshot, API owns
provider/header construction.

Full path/symbol/analytics-auth historical screening found no complete prior
closure NO-GO; older AuthProvider and HTTP client diagnostics remain separate.
Only analytics source consumer/manifest edge; no feature/build/platform alternate
consumer or handwritten Bazel edge. Workspace path API edge already available.

PM accepts standalone transitive feature-request narrowing: concrete path had
requested login model-provider-auth and AWS/realtime/feedback/OTEL/transport/TLS
dependencies; other callers independently request needed features. This does
not prove final unified features equal, fewer downloads/builds or runtime gain.

Same fixed reviewer actual diff PASS before Cargo, commit/log closeout PASS.
Serial jobs2/incremental0/devdebug0/testdebug0, all locked exit0:
analytics lib74 passed/0filtered41.08s; all-target check26.12s;
API request_auth focused3 passed/67filtered13.94s; app-server debug26.26s.
Diff check PASS. Tests/check no warnings; build existing linker/proc-macro warnings.
No extra tests or suite repetition. API3 tests cover Bearer headers/account/
fedramp, not full AgentIdentity→analytics HTTP/auth recovery E2E.
Evidence /tmp/round177-dev1-validation/{report.json,analytics_tests.log,
analytics_check.log,auth_tests.log,build.log}. Free74824822784→73460162560bytes,
target10217212→11561864KiB; nativearm64/debug reused, no hydration/cache mutation.
Historical materials retained.

Canonical complete frontend/release app-server Capsule build and restart PASS.
Release sha256:3e8c2d8b5fcb83e9773246186ba6f2d71c25f15eb21e2a98d2e054a3ab7bd7b8;
candidate/actual source a979f58240e83f93118cf3edb3f58c44e2891743.
Candidate/actual manifests equal including metadata; release authorities,
entrypoint and deep/strict signature PASS. App-server SHA256
4ec9323320a5c8bf57427d4b852cce27275df3901eb0a6b1a135a442f0626bae.
Control548720; unique Launcher22263→payload33651→app-server33679 chain.
New-release lastDiagnostic null; old same-release supervisor_retry remains
blocked_stable_shell_delivery, not repaired by this delivery.

Six Done persisted statuses/model/path, complete rollout SHA256/bytes and all
typed event counts exactly equal before/after; active /self resumed.
Baseline followed owner/reviewer closeout. Reused round167 snapshot/verifier
with round177 evidence paths. Evidence /tmp/morpheus-round177-{build.log,
capsule.json,before.json,after.json,verification.json,control.json}.
Installed-effective; no repeated Cargo tests or further restart required.
