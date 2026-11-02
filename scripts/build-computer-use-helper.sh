#!/bin/sh
set -eu

repo_root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
source_file="$repo_root/apps/root-worker-prototype/electron/computerUseMacNative.swift"
output_dir="$repo_root/.morpheus/bin"
output_file="$output_dir/root-worker-computer-use"

mkdir -p "$output_dir"
swiftc \
  "$source_file" \
  -O \
  -framework AppKit \
  -framework ApplicationServices \
  -framework ScreenCaptureKit \
  -framework Security \
  -o "$output_file"
chmod 755 "$output_file"
printf '%s\n' "$output_file"
