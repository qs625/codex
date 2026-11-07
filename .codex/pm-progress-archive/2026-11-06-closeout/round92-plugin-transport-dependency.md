# Round92: plugin concrete transport dependency retirement

373c163269a72bc2c3632f57a433f3a0a19dd37e Git merged;2 files pure deletion2.
plugin-service manifest and matching lock array each lose transport-client only.
Other deps/package/workspace/Bazel/source/API/features unchanged; no dev move.
Complete source/target/cfg/alias/group/glob/hidden/non-Rust/include/macro inventory
found no concrete transport_client consumer. No build/examples/custom targets/
links/proc macro/init. BUILD uses derived all_crate_deps and compile_data only.
Full archive/exclusions found old startup-sync helper work, not this edge NO-GO.

Actual remote requests use transport-client-types Request/Response and injected
model-service-api HttpClientApi/SharedHttpClientApi/ProviderHttpRequest.
tool_service_api::DiscoverablePluginInfo has real discoverable/test consumers,
so that separate dependency remains. HTTP/auth/cache/retry/diagnostics untouched.
Plugin Request::new defaults compression None; no compression/preparation API
consumer. Removing concrete edge can narrow standalone body-compression and
reqwest json/rustls/native-roots/stream activation. PM accepts unused transitive
feature narrowing, does not claim final union or public potential compression/
external feature-combination equivalence. Rustls setup is explicit calls,
not automatic initialization. Dev login/model-service still pull transport.

Fixed reviewer audit GO and actual final diff PASS before all Rust; no later
diff edits. Manual exact lock deletion accepted by --locked,no metadata/fmt.
CARGO_INCREMENTAL=0 sequential manifest codex-rs/Cargo.toml:
- plugin-service --lib --locked check PASS24.19s.
- plugin-service --all-targets --locked check PASS22.41s.
- app-server --bin app-server --locked debug build PASS24.28s.
No equivalent all-features repeat for crate without local features.
Lib check supports selected normal-root compilation; all-targets dev feature
unification remains a coverage limit, not feature equality proof.
No tests,HTTP/TLS/sync/recovery E2E,Bazel or cross-platform execution claimed.
Logs /tmp/round92-dev2-{lib,all-targets,app-server}.log.
Disk16.45→15.33GiB,2s10GiB monitor untriggered,no cache/hydration.
Existing linker/future-incompat warnings only; diff check PASS,owner clean/idle.
Stable rule recorded,no new preference/agent-rule change.

Low-risk pending_capsule_delivery; installed1f3dd2ed/source57c989954 predates
this graph. No installed-content-equivalence claim before complete producer.

Round93 full Capsule build/restart/verification closes gap:release0f7cadf2,
actual source16ed31dfc includes graph. Manifest/signature/hash/process PASS,
six full Done snapshots unchanged. Installed-effective,pending cleared; see
round93-capsule-delivery.md.
