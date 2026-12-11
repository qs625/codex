#!/bin/sh
# Container entrypoint for the Morpheus app-server on TCE.
#
# TCE launches this via runtime.app_path=bin/start.sh and exposes primary port
# 8080 (http). The app-server speaks JSON-RPC over WebSocket on that port, with
# capability-token auth because the listener is non-loopback (0.0.0.0).
set -eu

log() {
    printf '[start.sh] %s\n' "$*" >&2
}

die() {
    printf '[start.sh] ERROR: %s\n' "$*" >&2
    exit 1
}

SCRIPT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)

# The build lays the binary next to this script under output/bin/; fall back to
# /usr/local/bin for an image that installs it there instead.
if [ -x "$SCRIPT_DIR/app-server" ]; then
    APP_SERVER="$SCRIPT_DIR/app-server"
elif [ -x /usr/local/bin/app-server ]; then
    APP_SERVER=/usr/local/bin/app-server
else
    die "app-server binary not found next to start.sh ($SCRIPT_DIR) or at /usr/local/bin/app-server"
fi

export MORPHEUS_HOME="${MORPHEUS_HOME:-/root/.morpheus}"
mkdir -p "$MORPHEUS_HOME"

# This image only runs as a cloud sandbox instance, so mark it as such: the
# app-server then seeds MORPHEUS_HOME/config.toml with
# `[features] collab = false` / `multi_agent = false` / `enable_fanout = false`
# and re-asserts it after every config load, which disables the inter-agent
# tools (spawn_agent, followup_task, list_agents, read_agent, close_agent) even
# if a project/session layer tries to re-enable them. Set
# MORPHEUS_ENABLE_COLLAB_TOOLS=1 to opt a specific instance back in.
export MORPHEUS_CLOUD_INSTANCE="${MORPHEUS_CLOUD_INSTANCE:-1}"

# Capability-token file for WebSocket auth. The listener is non-loopback, so the
# app-server refuses to start without auth; a missing token file must fail loudly
# rather than silently downgrade.
WS_TOKEN_FILE="${MORPHEUS_WS_TOKEN_FILE:-/run/secrets/morpheus_ws_token}"
if [ ! -f "$WS_TOKEN_FILE" ]; then
    die "WebSocket capability token file not found: $WS_TOKEN_FILE (set MORPHEUS_WS_TOKEN_FILE to override)"
fi
if [ ! -s "$WS_TOKEN_FILE" ]; then
    die "WebSocket capability token file is empty: $WS_TOKEN_FILE"
fi

LISTEN_URL="${MORPHEUS_LISTEN_URL:-ws://0.0.0.0:8080}"

log "starting app-server: home=$MORPHEUS_HOME listen=$LISTEN_URL token_file=$WS_TOKEN_FILE"
exec "$APP_SERVER" \
    --listen "$LISTEN_URL" \
    --ws-auth capability-token \
    --ws-token-file "$WS_TOKEN_FILE" \
    --session-source mcp
