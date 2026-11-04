#!/bin/sh
set -eu

if [ "$(uname -s)" != "Darwin" ]; then
  printf '%s\n' "Computer Use helper build skipped: macOS only"
  exit 0
fi

repo_root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
source_file="$repo_root/apps/root-worker-prototype/electron/computerUseMacNative.swift"
output_dir="$repo_root/.morpheus/bin"
output_file="$output_dir/root-worker-computer-use"

mkdir -p "$output_dir"
if [ -x "$output_file" ] &&
  [ "$output_file" -nt "$source_file" ] &&
  [ "$output_file" -nt "$0" ]; then
  printf '%s\n' "$output_file"
  exit 0
fi

temporary_file="$output_file.tmp.$$"
trap 'rm -f "$temporary_file"' EXIT HUP INT TERM
swiftc \
  "$source_file" \
  -O \
  -framework AppKit \
  -framework ApplicationServices \
  -framework ScreenCaptureKit \
  -framework Security \
  -framework Network \
  -o "$temporary_file"
chmod 755 "$temporary_file"
mv -f "$temporary_file" "$output_file"
trap - EXIT HUP INT TERM
printf '%s\n' "$output_file"
