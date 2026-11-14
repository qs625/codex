Pinned Cargo trial
=================

This user's trial uses huacnlee/cargo **v0.102.0-9** (`e611c7a874df37e3a44338b6fb38993398f4bd94`).
It is installed at `~/.local/share/morpheus/cargo/v0.102.0-9/cargo`, without replacing
`~/.cargo/bin/cargo` (the rustup proxy). No automatic update or scheduled task is installed.
The arm64 macOS release archive SHA256 is
`6a6371f2c8988b8ee2965867145a03f0481881c702c05fb429a5f67d1e0998bb`.

`scripts/cargo-trial.cjs` is copied as executable `~/.local/share/morpheus/cargo/bin/cargo`.
The user's `.zshenv` prepends that bin after loading `.cargo/env`. New shells use it.
Desktop packaging uses `resolveCargoCommand` so an already running process with an
older PATH also finds the installed wrapper. Without that installation, normal Cargo
resolution remains available. `cargo +stable …` selects the corresponding rustup
compiler/documentation tools while keeping the fixed fork Cargo. Explicit RUSTC/RUSTDOC
overrides remain explicit overrides. No project toolchain or profile was changed.

For this machine, all four Morpheus worktrees share the existing project build cache:

- Actual directory: `/Users/bytedance/.morpheus/source_workspace/target`
- Compatibility symlink: `~/.cargo/targets/source_workspace-50c3ce8f` → that directory
- Registry/git dependency cache stays at `~/.cargo/targets/shared-deps` (cross-project).
- Checkout artifact exits remain `codex-rs/target/<profile>`, including the release
  paths read by Capsule packaging. They are different from the shared build root.

The fork ignores `--target-dir`, `CARGO_TARGET_DIR` and `build.build-dir`. Setting those
is not a way to move this cache. Installed artifact planning always asks Cargo metadata,
including when an environment target override is present. Stock Cargo metadata still
honors its normal override.

Cache migration requires idle Cargo/rustc/rustdoc/clippy processes and no open target
files. The existing project cache is renamed on the same volume and its old path is
replaced with a symlink; file inode/size/mtime/link manifests must match afterward.
The shared-deps directory is not moved. Do not remove the compatibility symlink:
the fork continues to address build units through that path.

The wrapper refuses the fork's `clean` subcommand: this fork removes the whole shared
build directory without acquiring build locks. Never point stock `cargo clean` at
the shared root either. Removing a checkout's local artifact exit does not clear the
shared build cache. Automatic fork GC still runs; its logical removed-byte count is
not proof of APFS physical space recovery. This release's idle-project directory
discovery skips symlinks, so it does not reclaim this entire migrated project root
when the project becomes idle. GC during this project's own builds still follows
the configured cache path. Keep the mapping during the trial.

After the 2026-11-15 diagnostic-artifact loss, the user configuration disables
build-directory GC:

```toml
[build.gc]
enabled = false
```

Pass `--config build.gc.enabled=false` explicitly on pinned Cargo invocations
as well. The wrapper now adds a final override for explicitly selected `build`,
`metadata`, and `test`, immediately before the test separator when present.
Other commands, aliases and external subcommands are forwarded unchanged and
still require the explicit flag; this is not protection for every Cargo route.
The official release archive matches the installed binary; the release
tag's exact source exits before build GC when this setting is false. Setting
only `frequency = "never"` is insufficient because superseded-unit collection
runs before that frequency check. Downloaded-cache GC is separate, and ordinary
builds can still replace outputs. Keep long-lived diagnostic executables and
symbols outside build-cache ownership; hash manifests alone do not preserve them.
The original guardian diagnostic executable and 257 related outputs were lost
to automatic GC and have not been restored.

Rollback
--------

For one desktop build, set `MORPHEUS_CARGO_STOCK=1`; packaging resolves the untouched
`~/.cargo/bin/cargo`. For a shell command, invoke `~/.cargo/bin/cargo` explicitly.
These select stock Cargo, not the fork cache root. Do not set `CARGO_TARGET_DIR` to
the shared root. Normal stock output is the checkout's `codex-rs/target`.

To end the trial, remove only the Cargo trial PATH line from `.zshenv` and rename
`~/.local/share/morpheus/cargo/bin/cargo` to `cargo.disabled` so desktop resolution
falls back too. Open a new shell or run `rehash`. Keep the payload and cache for
inspection; neither rollback step deletes build data. If desired later, with all
builds idle, unlink the compatibility symlink, rename the canonical shared directory
back to its original `~/.cargo/targets/source_workspace-50c3ce8f` location, and remove
the temporary local `/target/` Git exclude. This is not required just to use stock Cargo.

Observe build success, incremental growth, GC behavior and artifact paths over the
next few days. This trial does not claim a measured speedup over stock Cargo.
