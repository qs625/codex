# TEMPORARY probe: verify the ICM git build environment before writing the real
# image. Replaced by the multi-stage app-server build once these facts are known.
FROM hub.byted.org/compile/rust.compile.lyra:05de3f3b28e71f124f906952cb8bae76

ENV RELAY=http://sys-proxy-rd-relay.byted.org:8118
ENV V8_URL=https://github.com/denoland/rusty_v8/releases/download/v146.4.0/librusty_v8_release_x86_64-unknown-linux-gnu.a.gz

RUN { \
      echo "== toolchain"; rustc --version; cargo --version; uname -m; \
      head -3 /etc/os-release; \
      echo "== resources"; nproc; free -g; df -h /; \
      echo "== crates.io direct"; \
      curl -sSI --max-time 20 https://index.crates.io/config.json | head -1 || echo "index unreachable"; \
      curl -sSI --max-time 20 https://static.crates.io/crates/v8/146.4.0/download | head -1 || echo "static unreachable"; \
      echo "== github direct"; \
      curl -sSI --max-time 20 https://github.com | head -1 || echo "github unreachable"; \
      echo "== github via relay"; \
      curl -sSI --max-time 30 -x "$RELAY" https://github.com | head -1 || echo "github relay unreachable"; \
      echo "== crates via relay"; \
      curl -sSI --max-time 30 -x "$RELAY" https://index.crates.io/config.json | head -1 || echo "index relay unreachable"; \
      echo "== rusty_v8 direct"; \
      curl -sSIL --max-time 30 "$V8_URL" | grep -iE '^(HTTP/|content-length)' || echo "v8 direct unreachable"; \
      echo "== rusty_v8 via relay"; \
      curl -sSIL --max-time 60 -x "$RELAY" "$V8_URL" | grep -iE '^(HTTP/|content-length)' || echo "v8 relay unreachable"; \
    } > /probe.txt 2>&1 || true

CMD ["cat", "/probe.txt"]
