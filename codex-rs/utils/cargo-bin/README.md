# codex-utils-cargo-bin

Helpers for locating binaries and fixtures from Cargo-built tests. There is no
runfiles indirection: everything resolves from Cargo's own environment.

Function behavior:
- `cargo_bin`: reads `CARGO_BIN_EXE_*` environment variables (set by
  `cargo test`) and only accepts absolute paths that exist; otherwise it falls
  back to `assert_cmd::Command::cargo_bin` and returns an error.
- `find_resource!`: used by tests to locate fixtures relative to the calling
  crate's `CARGO_MANIFEST_DIR`.
- `repo_root`: walks up from the `repo_root.marker` file next to this crate to
  find the repository root.
