# Round101: unused tool configuration conveniences retired

Owner dev2, branch refactor/round101-retire-unused-tool-config-apis.
Base ba9ad565ab829cea3609e8737611f086de3178a7.
Commit d3a8bcb92c9f189028292865bf555f50cdef16d6, PM Git merged.

Full archive/exclusions exact-path/symbol gate found no complete previous NO-GO
for these two closures. Capability negotiation and real nested execution
boundaries were not reopened.

Removed normalize_output_image_detail plus root reexport, and
ToolsConfig::for_code_mode_nested_tools. Hidden/source/alias/group/glob/reexport,
method-item, macro and real test wiring inventory found no consumer.
No generated/build-script consumer or target tests to migrate.
Strict3 files,21 deletions; original19-line estimate omitted adjacent empty lines,
explicitly accepted by PM before actual review. No imports/dependencies/Bazel
or caller changes. PM accepted external Rust source-breaking API retirement;
repository zero consumers does not prove external compatibility.

Real image requests remain under tool-service capability/detail dispatch.
Getter and output sanitizer retain real consumers. Nested specs remain directly
assembled by domain planning; no claim that this equals the retired clone.
Clone, flags, builders, provider-neutral capabilities and recovery stay intact.

Fixed reviewer independently audited GO then reviewed actual complete diff with
Final PASS. Cargo began afterward at 2026-11-07 23:23:59+08; no subsequent edits.
Serial commands from dev2, all CARGO_INCREMENTAL=0, manifest codex-rs/Cargo.toml
and --locked:

- check -p tool-config --lib: exit0,16.65s; /tmp/round101-dev2-tool-config.log.
- check -p codex-tool-service --lib: exit0,25.44s; /tmp/round101-dev2-tool-service.log.
- build -p app-server --bin app-server: exit0,31.95s; /tmp/round101-dev2-app-server.log.

diff check passed; submitted checkout clean. Existing linker/future-compatibility
warnings only. Two-second disk/lock/diff guards did not trigger; lowest135.39GiB.
No hydrate/copy/clean/release/metadata/all-target/tests/fmt.
Compilation is not tests or nested/provider/output/recovery E2E.

Low-risk pending_capsule_delivery; current installed fe27b083 source c34013c9c
does not yet include this retirement. No runtime performance claim.

Delivery closeout: round103 complete Capsule3b1869fd/source327f7b570 installed,
manifest/signature/hash/process/control and six Done snapshot checks passed.
Installed-effective, pending cleared; see round103-capsule-delivery.md.
