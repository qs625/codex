# TEMPORARY probe: verify the ICM git build environment before writing the real
# image. Replaced by the multi-stage app-server build once these facts are known.
FROM rust:1.91-slim

RUN set -eux; \
    rustc --version; \
    cargo --version; \
    uname -m; \
    cat /etc/os-release | head -3; \
    nproc; \
    (free -g || true); \
    (df -h / | tail -1)

RUN set -eux; \
    (curl -sSI --max-time 20 https://github.com | head -1) || echo "github: unreachable"; \
    (curl -sSI --max-time 20 https://static.crates.io | head -1) || echo "crates: unreachable"; \
    (curl -sSI --max-time 20 https://index.crates.io/config.json | head -1) || echo "index: unreachable"

RUN set -eux; \
    (curl -sSI --max-time 20 -x http://sys-proxy-rd-relay.byted.org:8118 https://github.com | head -1) \
        || echo "github via relay: unreachable"

RUN set -eux; \
    url="https://github.com/denoland/rusty_v8/releases/download/v146.4.0/librusty_v8_release_x86_64-unknown-linux-gnu.a.gz"; \
    (curl -sSIL --max-time 30 -x http://sys-proxy-rd-relay.byted.org:8118 "$url" | grep -iE '^(HTTP/|content-length)' | tail -3) \
        || echo "rusty_v8 via relay: unreachable"

CMD ["/bin/sh"]
