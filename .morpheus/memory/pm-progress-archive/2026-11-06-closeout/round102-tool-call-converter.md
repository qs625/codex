# Round102: unused invocation metadata converter retired

Owner dev2, branch refactor/round102-retire-invocation-metadata-converter.
Base16384ae737fb524476726cd7927212ce99136d2d.
Commit20946729c0d0a34c6ef04b8eb03ec140f874313f, PM Git merged.

Full archive/exclusions exact-symbol/path/crate gate found no complete previous
NO-GO for into_invocation_metadata. Prior from_response_item borrowing and
parse_json_arguments sharing were different closures, not reopened.
Hidden source, alias/group/glob/reexport, method-item, trait/macro/generated,
non-Rust/test/example inventory found no consumer of this public convenience.

Strictly tool_call.rs minus14 lines: complete13-line method plus adjacent empty
line. Metadata/Source types and all public exports, imports, impl, response
conversion, parameter validation and12 connected inline tests remain.
No replacement wrapper or authority. Real dispatch keeps separate ToolCall and
source inputs. PM accepted potential external Rust source-breaking cost.

Fixed reviewer audit GO then actual complete diff Final PASS preceded Cargo,
which started2026-11-07 23:32:52+08. No later code changes.
Serial CARGO_INCREMENTAL=0, manifest codex-rs/Cargo.toml, --locked:

- cargo check -p tool-types --lib: exit0,9.12s;
  /tmp/round102-dev2-tool-types.log.
- cargo build -p app-server --bin app-server: debug exit0,36.91s;
  /tmp/round102-dev2-app-server.log.

diff check passed, committed checkout clean. Existing linker/future-compatibility
warnings only. Two-second disk/lock/diff guards passed,minimum135.28GiB.
No cache operations/tests/all-target/fmt/metadata/release.
Compilation is not tests or dispatch/provider/recovery E2E.

Pending full Capsule with round101; installed fe27b083/sourcec34013c9c
does not yet include these changes.

Delivery closeout: round103 complete Capsule3b1869fd/source327f7b570 installed,
manifest/signature/hash/process/control and six Done snapshot checks passed.
Installed-effective, pending cleared; see round103-capsule-delivery.md.
