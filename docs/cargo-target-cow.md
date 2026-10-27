# Cargo target CoW hydration

On macOS/APFS, a fixed development checkout whose `codex-rs/target` is
completely absent can clone the canonical main checkout's target:

```shell
cargo clean --manifest-path codex-rs/Cargo.toml
./scripts/cargo-target-cow.py hydrate
cargo build --manifest-path codex-rs/Cargo.toml
```

Those commands run from the fixed dev checkout root. Alternatively, enter the
workspace first:

```shell
cd codex-rs
cargo clean
../scripts/cargo-target-cow.py hydrate
cargo build
```

Cargo aliases only dispatch Cargo commands; a repo-local `cargo cow` would
therefore require either compiling a helper into the just-cleaned target or
installing a `cargo-cow` executable on `PATH`. This initial version deliberately
avoids both bootstrap paths.

The helper accepts only the three fixed dev checkouts. It verifies the
canonical target is Git-ignored and has `CACHEDIR.TAG`, rejects an existing
destination (even an empty one), checks that canonical `cargo`/`rustc`
processes are idle (conservatively, any exact `cargo` or `rustc` process must
stop), clones inside an exclusively created private sibling staging directory
with fd-anchored macOS `clonefileat(2)`, rechecks for Cargo/Rustc writers and
path identity changes, and publishes with an fd-anchored exclusive atomic rename.
Unsupported CoW cloning fails without making a full copy. Output includes the
source, destination, and `hydrated` or `failure` status.

Hydration is explicit initialization only. Run it only after `cargo clean`
(or another cleanup) has removed the dev checkout's entire target. It is not
attached to `cargo build`, `cargo test`, or `cargo check`, and native
`cargo clean` is not wrapped. After merging or rebasing main, run Cargo
normally; do not hydrate or synchronize an existing target. Cargo remains
responsible for deciding which artifacts are fresh. If later writes consume
too much physical space, repeat `cargo clean` → repo-local hydrate → the
ordinary Cargo command.
