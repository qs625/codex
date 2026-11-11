# Round94: unused thread-store thiserror edge

Commit e56de818169fc5498ce251d713723bafe9cb59e2 Git merged.
Exactly2 files pure deletion2: normal thiserror manifest edge and thread-store
lock array thiserror2.0.18. No other ordering/package/workspace/source/API/
features/Bazel/test changes,no dev move or replacement error wrapper.

Complete target/cfg/alias/group/glob/hidden/include/derive closure found no
macro consumer. Single lib thread_store,no features/build/examples/bin/external
test/bench/links/generated targets. Root reexports thread-store-api errors:
ThreadStoreError Debug plus manual Display/Error,default source unchanged.
Concrete uses API type; writer I/O/append/flush/metadata/shutdown ack/recovery
not re-audited or changed. Protocol still has actual thiserror derives.
Workspace2.0.17 semver resolves2.0.18; real1.x/2.x/impl package nodes retained.
No claim about final macro compilation removal or all feature-set equality.
Bazel derived all_crate_deps requires no manual edits.
Full archive/exclusions found other store implementations,not this edge NO-GO.

Fixed reviewer independent audit GO and actual complete Final PASS before Rust.
CARGO_INCREMENTAL=0 serial manifest codex-rs/Cargo.toml:
- thread-store --all-targets --locked check PASS1m00s.
- app-server --bin app-server --locked debug build PASS58.41s.
No tests/fmt/metadata/cache/hydration. Compile not test execution,cross-platform
or recovery E2E; historical test failures not expanded.
Logs /tmp/round94-dev1-{check,app-debug}.log.
Lock diff remained byte-identical to reviewed diff; diff check PASS.
Disk14.63→13.40GiB,2s10GiB stop untriggered. Existing linker/future warnings.
Owner tracked clean, historical design/generated assets preserved; idle.
Stable fact recorded,no preference/agent-rule change.

Low-risk pending_capsule_delivery; installed0f7cadf2/source16ed31dfc predates
this dependency graph. No installed-content-equivalence claim.

Round95 full Capsule build/restart/verification closes gap:release28cccef4,
actual sourcef233683c1 includes graph. Manifest/signature/hash/process PASS,
six full Done snapshots unchanged. Installed-effective,pending cleared; see
round95-capsule-delivery.md.
