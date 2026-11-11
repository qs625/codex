# Round104: unused invocation metadata DTO retired

Owner dev2, branch refactor/round104-retire-unused-invocation-metadata.
Base0f99961408e14c0b476e1617f41acd7198a17369.
Commit0561845819990f989d53ceec026af4ab10a9657c, PM Git merged.

Independent DTO inventory, not inference from round102 method retirement.
Full archive/exclusions exact path/symbol/crate check found no complete DTO
NO-GO; round102 scope exclusion and earlier response/argument work not reopened.
Hidden/reexport/alias/group/glob/generic/associated-type/macro/generated/
schema/serde/non-Rust/test/example inventory found only definition+two exports.
Only Clone/Debug derives, no wire schema or producer/consumer.

Strict3 Rust files minus15 lines: complete DTO documentation/derive/struct with
adjacent empty line13, tool-types root reexport1, tool-service-api reexport1.
No mirror/wrapper. ToolCallSource/ToolCall/imports/dependencies/impl/12 inline
parsing/response tests and real dispatch/trace/persistence/recovery preserved.
PM separately accepted external source-breaking through both public type paths,
including construction, field access, annotation, Clone/Debug/bounds.

Fixed reviewer audit GO and actual complete diff Final PASS preceded Cargo,
which started2026-11-07 23:47:59+08. No later source edits.
Serial CARGO_INCREMENTAL=0, manifest codex-rs/Cargo.toml, --locked:

- check -p tool-types --lib: exit0,1.39s; /tmp/round104-dev2-tool-types.log.
- check -p codex-tool-service-api --lib: exit0,20.55s;
  /tmp/round104-dev2-tool-service-api.log.
- build -p app-server --bin app-server: debug exit0,36.12s;
  /tmp/round104-dev2-app-server.log.

diff check passed, committed checkout clean. Existing linker/future-compatibility
warnings only. Two-second disk/lock/diff guards passed; minimum134.65GiB.
No cache operations/tests/all-target/fmt/metadata/release. Compilation is not
tests, external compatibility or dispatch/provider/recovery E2E.

Low-risk pending_capsule_delivery; installed3b1869fd/source327f7b570 does not yet
include this retirement.

Delivery closeout: round105 full build candidate686743db0 has same content release
3b1869fd as actual manifest327f7b570; only source metadata differs. Verified
installed-content-equivalent,pending cleared. Known same-release supervisor_retry
repeated and recovered; six Done snapshots equal. See round105-capsule-delivery.md.
