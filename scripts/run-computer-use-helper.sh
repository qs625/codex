#!/bin/sh
set -eu

repo_root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
"$repo_root/scripts/build-computer-use-helper.sh" >/dev/null
exec "$repo_root/.morpheus/bin/root-worker-computer-use" mcp-server
