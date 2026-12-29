#!/bin/sh
# Morpheus desktop first-install script (macOS arm64).
#
#   curl -fsSL https://sia-workflow.byted.org/morpheus/api/client-release/download/install.sh | sh
#
# Downloads the latest DMG from the client-release feed, verifies its
# signature (deep + strict, non-adhoc, pinned Authority), replaces
# /Applications/Root Worker Prototype.app atomically, strips the quarantine
# attribute and launches the app.

set -eu

BASE_URL="${MORPHEUS_CLIENT_RELEASE_BASE:-https://sia-workflow.byted.org/morpheus/api/client-release}"
FEED_URL="${MORPHEUS_CLIENT_UPDATE_FEED_URL:-$BASE_URL/latest}"
APP_NAME="Root Worker Prototype"
DEST_DIR="${MORPHEUS_INSTALL_DIR:-/Applications}"
DEST="$DEST_DIR/$APP_NAME.app"
EXPECTED_AUTHORITY="${MORPHEUS_CLIENT_UPDATE_AUTHORITY:-Codex Dev Local Signer}"
NO_OPEN="${MORPHEUS_INSTALL_NO_OPEN:-0}"

step() { printf '==> %s\n' "$1"; }
fail() { printf 'ERROR: %s\n' "$1" >&2; exit 1; }

[ "$(uname -s)" = "Darwin" ] || fail "this installer only supports macOS"
[ "$(uname -m)" = "arm64" ] || fail "this installer only supports Apple Silicon (arm64)"

command -v curl >/dev/null 2>&1 || fail "curl is required"
command -v hdiutil >/dev/null 2>&1 || fail "hdiutil is required"
command -v codesign >/dev/null 2>&1 || fail "codesign is required"

WORK="$(mktemp -d "${TMPDIR:-/tmp}/morpheus-install.XXXXXX")"
MOUNT=""
cleanup() {
  if [ -n "$MOUNT" ] && [ -d "$MOUNT" ]; then
    hdiutil detach "$MOUNT" >/dev/null 2>&1 || true
  fi
  rm -rf "$WORK"
}
trap cleanup EXIT INT TERM

step "Fetching latest-mac.yml"
curl -fsSL --max-time 30 "$FEED_URL" -o "$WORK/latest-mac.yml" || fail "could not fetch $FEED_URL"
VERSION="$(sed -n 's/^version:[[:space:]]*//p' "$WORK/latest-mac.yml" | head -1 | tr -d '\r"'"'"' ')"
[ -n "$VERSION" ] || fail "could not determine the latest version from latest-mac.yml"
DMG_NAME="$(sed -n 's/^dmgPath:[[:space:]]*//p' "$WORK/latest-mac.yml" | head -1 | tr -d '\r"'"'"' ')"
[ -n "$DMG_NAME" ] || DMG_NAME="Root-Worker-Prototype-${VERSION}-arm64.dmg"
DMG_SHA512="$(sed -n 's/^dmgSha512:[[:space:]]*//p' "$WORK/latest-mac.yml" | head -1 | tr -d '\r"'"'"' ')"
DMG_URL="$BASE_URL/download/$DMG_NAME"
step "Latest version: $VERSION"
step "Downloading $DMG_URL"
curl -fsSL --max-time 600 "$DMG_URL" -o "$WORK/$DMG_NAME" || fail "download failed: $DMG_URL"

if [ -n "$DMG_SHA512" ]; then
  step "Verifying DMG checksum"
  ACTUAL_SHA512="$(openssl dgst -sha512 -binary "$WORK/$DMG_NAME" | openssl base64 -A)"
  [ "$ACTUAL_SHA512" = "$DMG_SHA512" ] || fail "DMG sha512 mismatch"
fi

step "Mounting DMG"
MOUNT="$(hdiutil attach -nobrowse -readonly -noautoopen "$WORK/$DMG_NAME" | grep -o '/Volumes/.*$' | tail -1)"
[ -n "$MOUNT" ] && [ -d "$MOUNT" ] || fail "could not mount $DMG_NAME"
SRC="$MOUNT/$APP_NAME.app"
[ -d "$SRC" ] || fail "DMG does not contain $APP_NAME.app"

step "Verifying code signature"
codesign --verify --deep --strict "$SRC" || fail "codesign verification failed"
DETAILS="$(codesign -dv --verbose=2 "$SRC" 2>&1 || true)"
case "$DETAILS" in
  *adhoc*) fail "refusing ad-hoc signed app" ;;
esac
printf '%s\n' "$DETAILS" | grep -q "Authority=$EXPECTED_AUTHORITY" || fail "unexpected signing authority (expected $EXPECTED_AUTHORITY)"

step "Installing to $DEST"
mkdir -p "$DEST_DIR"
STAGING="$DEST_DIR/.$APP_NAME.app.staging.$$"
rm -rf "$STAGING"
ditto "$SRC" "$STAGING" || fail "copy failed"
rm -rf "$DEST"
mv "$STAGING" "$DEST" || fail "could not move app into $DEST_DIR"

step "Removing quarantine attribute"
xattr -dr com.apple.quarantine "$DEST" >/dev/null 2>&1 || true

hdiutil detach "$MOUNT" >/dev/null 2>&1 || true
MOUNT=""

if [ "$NO_OPEN" != "1" ]; then
  step "Launching $APP_NAME"
  open "$DEST" || true
fi
step "Installed $APP_NAME $VERSION to $DEST"
