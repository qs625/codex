#!/bin/sh
set -eu

if [ "$(uname -s)" != "Darwin" ]; then
  printf '%s\n' "Computer Use helper build skipped: macOS only"
  exit 0
fi

repo_root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
source_dir="$repo_root/apps/root-worker-prototype/electron"
source_file="$source_dir/computerUseMacNative.swift"
output_dir="$repo_root/.morpheus/bin"
output_file="$output_dir/root-worker-computer-use"

is_up_to_date() {
  [ -x "$output_file" ] || return 1
  [ -e "$source_file" ] || return 1
  [ "$output_file" -nt "$0" ] || return 1
  for swift_file in "$source_dir"/*.swift; do
    [ -e "$swift_file" ] || continue
    [ "$output_file" -nt "$swift_file" ] || return 1
  done
  return 0
}

mkdir -p "$output_dir"
if is_up_to_date; then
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
