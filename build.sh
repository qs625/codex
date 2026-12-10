#!/bin/sh
# SCM build entrypoint for the Morpheus TCE service (sia.cp.morpheus_control).
#
# The SCM repo is configured with compile_mode=scm-script and
# compile_script_path=build.sh, product_upload_type=output_dir. This script
# compiles the Linux x86_64 release binaries and lays them out under
# output/bin/, which is what TCE uploads and what runtime.app_path (bin/start.sh)
# points into.
#
# Toolchain mirrors Dockerfile and .codebase/pipelines/app-server-linux.yaml so
# the SCM build matches the Bits release build.
set -eu

SCRIPT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
CODEX_RS="$SCRIPT_DIR/codex-rs"
OUTPUT_DIR="$SCRIPT_DIR/output"
BIN_DIR="$OUTPUT_DIR/bin"

log() {
    printf '[build.sh] %s\n' "$*" >&2
}

die() {
    printf '[build.sh] ERROR: %s\n' "$*" >&2
    exit 1
}

[ -d "$CODEX_RS" ] || die "codex-rs workspace not found at $CODEX_RS"

command -v cargo >/dev/null 2>&1 || die "cargo not found on PATH; the SCM build image must provide the Rust toolchain"

# Reuse the toolchain baked into the build image. codex-rs/rust-toolchain.toml
# requests channel "stable", which makes rustup try to install a fresh toolchain
# and fails on the image's cross-device /root/.rustup layout (os error 18).
export RUSTUP_TOOLCHAIN="${RUSTUP_TOOLCHAIN:-stable-x86_64-unknown-linux-gnu}"

# ICM/SCM builders expose many cores but little memory, so cap cargo
# parallelism. Skip debug info and incremental builds: they inflate the link
# step and the binary is stripped anyway.
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-4}"
export CARGO_INCREMENTAL=0
export CARGO_NET_RETRY="${CARGO_NET_RETRY:-5}"
export CARGO_HTTP_TIMEOUT="${CARGO_HTTP_TIMEOUT:-60}"
export CARGO_PROFILE_RELEASE_DEBUG=0
export CARGO_PROFILE_RELEASE_SPLIT_DEBUGINFO=off

# GitHub (patched cargo git deps and the rusty_v8 archive) is not reachable
# directly from the build network; route it over the internal relay. Internal
# hosts stay on no_proxy so the rust.byted.org registry keeps connecting
# directly. These are inert when the variables are already set.
export http_proxy="${http_proxy:-http://sys-proxy-rd-relay.byted.org:8118}"
export https_proxy="${https_proxy:-http://sys-proxy-rd-relay.byted.org:8118}"
export no_proxy="${no_proxy:-.byted.org,localhost,127.0.0.1}"
export NO_PROXY="$no_proxy"
export CARGO_NET_GIT_FETCH_WITH_CLI=true

log "toolchain=$(rustc --version 2>&1 || echo missing) cargo=$(cargo --version 2>&1 || echo missing)"

# Pre-place the rusty_v8 prebuilt archive where build.rs looks for it
# ($CARGO_HOME/.rusty_v8/<url with every non-alphanumeric byte as '_'>), so the
# build does not have to download it mid-compile. A pre-fetch failure is not
# fatal: the build step retries the same URL through the proxy and its error
# names the real cause.
v8_url="https://github.com/denoland/rusty_v8/releases/download/v146.4.0/librusty_v8_release_x86_64-unknown-linux-gnu.a.gz"
v8_escaped=$(printf '%s' "$v8_url" | tr -c 'A-Za-z0-9' '_')
v8_cache_dir="${CARGO_HOME:-$HOME/.cargo}/.rusty_v8"
if mkdir -p "$v8_cache_dir" 2>/dev/null; then
    if [ -s "$v8_cache_dir/$v8_escaped" ]; then
        log "rusty_v8 archive already cached"
    elif command -v curl >/dev/null 2>&1 && curl -fsSL --retry 3 --connect-timeout 20 --max-time 600 "$v8_url" -o "$v8_cache_dir/$v8_escaped.part"; then
        mv "$v8_cache_dir/$v8_escaped.part" "$v8_cache_dir/$v8_escaped"
        log "pre-fetched rusty_v8 archive"
    else
        rm -f "$v8_cache_dir/$v8_escaped.part"
        log "WARNING: rusty_v8 pre-fetch failed; the build will retry it through the proxy"
    fi
else
    log "WARNING: could not create $v8_cache_dir; skipping rusty_v8 pre-fetch"
fi

mkdir -p "$BIN_DIR"

# Keep the linker inside the builder's memory budget when lld is available.
if command -v ld.lld >/dev/null 2>&1 || command -v lld >/dev/null 2>&1; then
    RUSTFLAGS="${RUSTFLAGS:-} -C link-arg=-fuse-ld=lld"
    export RUSTFLAGS
fi

cd "$CODEX_RS"

# `cargo fetch --locked` retries because the relay proxy 401s a different
# single git dependency on some attempts; compiling offline afterwards keeps
# network flakes separate from real failures.
log "fetching cargo dependencies"
attempt=1
while [ "$attempt" -le 20 ]; do
    if cargo fetch --locked; then
        break
    fi
    log "cargo fetch failed (attempt $attempt/20), retrying"
    if [ "$attempt" -eq 20 ]; then
        die "cargo fetch failed after 20 attempts"
    fi
    attempt=$((attempt + 1))
    sleep 5
done

log "building app-server (release, x86_64-linux)"
cargo build --locked --offline --release -p app-server --bin app-server

app_server_out="$CODEX_RS/target/release/app-server"
[ -x "$app_server_out" ] || die "expected app-server binary at $app_server_out"
if command -v strip >/dev/null 2>&1; then
    strip --strip-all "$app_server_out" -o "$BIN_DIR/app-server"
else
    cp "$app_server_out" "$BIN_DIR/app-server"
fi
chmod 755 "$BIN_DIR/app-server"
log "app-server -> $BIN_DIR/app-server"

# morpheus-control is the central TCE control service. It may not exist yet in
# every checkout (it lands in a later tranche); compile it when present and skip
# cleanly when it is not part of the workspace, so this build never fails just
# because that crate has not merged.
if grep -Eq '^[[:space:]]*"morpheus-control",?[[:space:]]*$' Cargo.toml; then
    log "building morpheus-control (release, x86_64-linux)"
    cargo build --locked --offline --release -p morpheus-control
    control_out="$CODEX_RS/target/release/morpheus-control"
    [ -x "$control_out" ] || die "expected morpheus-control binary at $control_out"
    if command -v strip >/dev/null 2>&1; then
        strip --strip-all "$control_out" -o "$BIN_DIR/morpheus-control"
    else
        cp "$control_out" "$BIN_DIR/morpheus-control"
    fi
    chmod 755 "$BIN_DIR/morpheus-control"
    log "morpheus-control -> $BIN_DIR/morpheus-control"
else
    log "morpheus-control crate not present in workspace; skipping (expected before that tranche merges)"
fi

# Ship the container entrypoint next to the binaries. bin/start.sh is the
# runtime.app_path TCE launches.
cp "$SCRIPT_DIR/bin/start.sh" "$BIN_DIR/start.sh"
chmod 755 "$BIN_DIR/start.sh"

log "build complete; output under $OUTPUT_DIR"
ls -l "$BIN_DIR" >&2 || true
