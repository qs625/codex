# Runtime image for the Morpheus app-server (linux/amd64).
#
# Built by ICM `--type git` straight from this repository: build_path is the
# repository-relative path of this file. The builder is the same internal lyra
# image that `.codebase/pipelines/app-server-linux.yaml` uses, so the toolchain
# (rustc 1.91.1, Debian 12 / glibc 2.36) matches the Bits release build.

FROM hub.byted.org/compile/rust.compile.lyra:05de3f3b28e71f124f906952cb8bae76 AS builder

# `codex-rs/rust-toolchain.toml` requests channel "stable", which makes rustup
# try to install a fresh toolchain; that fails on this image's /root/.rustup
# layout (os error 18). Pin the preinstalled toolchain instead, exactly like the
# Bits pipeline does.
ENV RUSTUP_TOOLCHAIN=stable-x86_64-unknown-linux-gnu

# ICM builders expose many cores but little memory, so cap cargo parallelism
# instead of letting it start one rustc per core.
ENV CARGO_BUILD_JOBS=4 \
    CARGO_INCREMENTAL=0 \
    CARGO_NET_RETRY=5 \
    CARGO_HTTP_TIMEOUT=60

# Debug info inflates the link step's memory use and the binary is stripped
# anyway.
ENV CARGO_PROFILE_RELEASE_DEBUG=0 \
    CARGO_PROFILE_RELEASE_SPLIT_DEBUGINFO=off

# GitHub (the two patched cargo git dependencies and the rusty_v8 archive) goes
# through the internal relay. Internal hosts (apt mirror, rust.byted.org
# registry) are listed in no_proxy so they keep connecting directly.
ENV http_proxy=http://sys-proxy-rd-relay.byted.org:8118 \
    https_proxy=http://sys-proxy-rd-relay.byted.org:8118 \
    no_proxy=.byted.org,localhost,127.0.0.1 \
    NO_PROXY=.byted.org,localhost,127.0.0.1 \
    CARGO_NET_GIT_FETCH_WITH_CLI=true

WORKDIR /src

# `bwrap`'s build script compiles vendored bubblewrap with `cc` and links
# libcap via pkg-config. `lld` keeps the final link inside the builder's memory
# budget. git is needed because the patched dependencies are git dependencies.
RUN set -eux; \
    apt-get update; \
    DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
        pkg-config libcap-dev lld ca-certificates curl git; \
    rm -rf /var/lib/apt/lists/*; \
    git config --global http.https://github.com/.proxy "$http_proxy"

# Pre-place the rusty_v8 prebuilt archive where build.rs looks for it
# ($CARGO_HOME/.rusty_v8/<url with every non-alphanumeric byte as '_'>), so the
# build never downloads it during compilation.
RUN set -eux; \
    url="https://github.com/denoland/rusty_v8/releases/download/v146.4.0/librusty_v8_release_x86_64-unknown-linux-gnu.a.gz"; \
    escaped="$(printf '%s' "$url" | tr -c 'A-Za-z0-9' '_')"; \
    cache_dir="${CARGO_HOME:-/root/.cargo}/.rusty_v8"; \
    mkdir -p "$cache_dir"; \
    curl -fsSL --retry 5 --connect-timeout 20 --max-time 900 "$url" -o "$cache_dir/$escaped"; \
    ls -lh "$cache_dir/$escaped"

# Only the Rust workspace is needed; .dockerignore keeps target/ and the rest of
# the repository out of the build context.
COPY codex-rs /src/codex-rs

WORKDIR /src/codex-rs

RUN set -eux; \
    for attempt in $(seq 1 5); do cargo fetch --locked && break; \
        echo "cargo fetch failed (attempt $attempt/5), retrying"; sleep 5; \
        [ "$attempt" = 5 ] && exit 1; done; \
    RUSTFLAGS="-C link-arg=-fuse-ld=lld" \
        cargo build --locked --offline --release -p app-server --bin app-server; \
    strip --strip-all target/release/app-server -o /usr/local/bin/app-server; \
    chmod 755 /usr/local/bin/app-server; \
    ls -lh /usr/local/bin/app-server; \
    file /usr/local/bin/app-server; \
    ldd /usr/local/bin/app-server; \
    objdump -T /usr/local/bin/app-server | grep -o 'GLIBC_[0-9.]*' | sort -Vu | tail -3

# Same Debian release as the builder (glibc 2.36), so the dynamically linked
# binary runs unchanged. libcap2 is required because the vendored bubblewrap is
# linked against the shared libcap at runtime.
FROM hub.byted.org/library/debian:bookworm-slim AS runtime

RUN set -eux; \
    apt-get update; \
    DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
        ca-certificates libcap2; \
    rm -rf /var/lib/apt/lists/*

COPY --from=builder /usr/local/bin/app-server /usr/local/bin/app-server

ENTRYPOINT ["/usr/local/bin/app-server"]
