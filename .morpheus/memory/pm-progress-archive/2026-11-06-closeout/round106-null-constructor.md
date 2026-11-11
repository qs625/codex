# Round106: unused null constructor retired

Owner dev2, branch refactor/round106-retire-unused-null-constructor.
Base10543a911009cb63237e1515a0da3b4213b48c8d.
Commitf5ad8d620a9dd6f4fbf5818271124f0f03fa6e9e, PM Git merged.

Full archive/exclusions exact-symbol/path/crate gate found no complete prior
NO-GO. Frontend JsonSchemaViewer and earlier sanitizer boundaries are different.
Hidden/alias/group/glob/UFCS/method-item/macro/generated/non-Rust/test/example
inventory found no constructor consumer. JsonSchema public type is also
reexported through tool-service-api; PM accepted source-breaking through both
paths for potential external calls/UFCS/function references.

Only json_schema.rs minus4 lines: complete3-line method and adjacent empty line.
No wrapper/mirror test. Null primitive, union, serde, fields, typed helper,
other constructors, parse singleton-null rejection and name mappings remain.
Four connected inline parsing tests remain, none called this constructor.
Benefit is reduced unused API maintenance surface, no performance claim.

Fixed reviewer audit GO then actual complete diff Final PASS preceded first
Cargo at2026-11-08 00:04:35+08; no later code changes.
Serial CARGO_INCREMENTAL=0, manifest codex-rs/Cargo.toml, --locked:

- check -p tool-types --lib: exit0,1.13s; /tmp/round106-dev2-tool-types.log.
- check -p codex-tool-service-api --lib: exit0,3.98s;
  /tmp/round106-dev2-tool-service-api.log.
- build -p app-server --bin app-server: debug exit0,36.59s;
  /tmp/round106-dev2-app-server.log.

diff check passed, committed checkout clean. Existing linker/future-compatibility
warnings only. Two-second disk/lock/diff guards passed,minimum134.297GiB.
PM chose lib matrix because no test/data contract changed.
No tests/all-target/fmt/metadata/release/cache operations.
Compilation is not parsing tests or schema/provider/recovery E2E.

Low-risk pending_capsule_delivery; installed3b1869fd/actual source327f7b570,
prior content-equivalent candidate686743db0 does not include this source cleanup.

Delivery closeout: round108 complete Capsulebba8ab97/source59a29da5b installed,
actual manifest/signature/hash/process/control and six Done snapshots PASS.
Installed-effective, pending cleared; see round108-capsule-delivery.md.
