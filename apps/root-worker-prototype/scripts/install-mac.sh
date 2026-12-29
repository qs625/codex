#!/bin/sh
# Morpheus desktop first-install script (macOS arm64).
#
#   curl -fsSL https://sia-workflow.byted.org/morpheus/api/client-release/download/install.sh | sh
#
# Downloads the latest DMG from the client-release feed, verifies its
# checksum (when the manifest carries one) and code signature (deep + strict,
# non-adhoc, pinned Authority), replaces
# /Applications/Root Worker Prototype.app atomically, strips the quarantine
# attribute and launches the app.
#
# Overridable for tests:
#   MORPHEUS_INSTALL_DIR            destination directory (default /Applications)
#   MORPHEUS_INSTALL_NO_OPEN        set to 1 to skip launching the app
#   MORPHEUS_INSTALL_ALLOW_RUNNING  set to 1 to replace a running copy
#   MORPHEUS_CLIENT_RELEASE_BASE    control-plane client-release base URL
#   MORPHEUS_CLIENT_UPDATE_FEED_URL latest-mac.yml URL
#   MORPHEUS_CLIENT_UPDATE_AUTHORITY expected signing authority
#   MORPHEUS_UPDATE_SIGNING_AUTHORITY legacy alias for the authority

set -eu

BASE_URL="${MORPHEUS_CLIENT_RELEASE_BASE:-https://sia-workflow.byted.org/morpheus/api/client-release}"
FEED_URL="${MORPHEUS_CLIENT_UPDATE_FEED_URL:-$BASE_URL/latest}"
APP_NAME="Root Worker Prototype"
DEST_DIR="${MORPHEUS_INSTALL_DIR:-/Applications}"
DEST="$DEST_DIR/$APP_NAME.app"
EXPECTED_AUTHORITY="${MORPHEUS_CLIENT_UPDATE_AUTHORITY:-${MORPHEUS_UPDATE_SIGNING_AUTHORITY:-Codex Dev Local Signer}}"
NO_OPEN="${MORPHEUS_INSTALL_NO_OPEN:-0}"
ALLOW_RUNNING="${MORPHEUS_INSTALL_ALLOW_RUNNING:-0}"

step() { printf '==> %s\n' "$1"; }
fail() { printf 'ERROR: %s\n' "$1" >&2; exit 1; }

[ "$(uname -s)" = "Darwin" ] || fail "this installer only supports macOS"
[ "$(uname -m)" = "arm64" ] || fail "this installer only supports Apple Silicon (arm64)"

command -v curl >/dev/null 2>&1 || fail "curl is required"
command -v hdiutil >/dev/null 2>&1 || fail "hdiutil is required"
command -v codesign >/dev/null 2>&1 || fail "codesign is required"

WORK="$(mktemp -d "${TMPDIR:-/tmp}/morpheus-install.XXXXXX")"
MOUNT_DIR="$WORK/mnt"
MOUNTED=0
cleanup() {
  if [ "$MOUNTED" = "1" ]; then
    hdiutil detach "$MOUNT_DIR" >/dev/null 2>&1 || true
  fi
  rm -rf "$WORK"
}
trap cleanup EXIT INT TERM HUP

if [ "$ALLOW_RUNNING" != "1" ] && [ -d "$DEST" ]; then
  if pgrep -f "$DEST/Contents/MacOS/" >/dev/null 2>&1; then
    fail "$APP_NAME is running from $DEST. Quit it first, then run this command again."
  fi
fi

step "Fetching latest-mac.yml"
curl -fsSL --retry 3 --retry-delay 2 --max-time 30 "$FEED_URL" -o "$WORK/latest-mac.yml" || fail "could not fetch $FEED_URL"
VERSION="$(sed -n 's/^version:[[:space:]]*//p' "$WORK/latest-mac.yml" | head -1 | tr -d '\r"'\'' ')"
[ -n "$VERSION" ] || fail "could not determine the latest version from latest-mac.yml"
DMG_NAME="$(sed -n 's/^dmgPath:[[:space:]]*//p' "$WORK/latest-mac.yml" | head -1 | tr -d '\r"'\'' ')"
[ -n "$DMG_NAME" ] || DMG_NAME="Root-Worker-Prototype-latest-arm64.dmg"
DMG_SHA512="$(sed -n 's/^dmgSha512:[[:space:]]*//p' "$WORK/latest-mac.yml" | head -1 | tr -d '\r"'\'' ')"
DMG_SIZE="$(sed -n 's/^dmgSize:[[:space:]]*//p' "$WORK/latest-mac.yml" | head -1 | tr -d '\r"'\'' ')"
case "$DMG_NAME" in
  */*|.|..) fail "latest-mac.yml dmgPath must be a file name, got: $DMG_NAME" ;;
esac
DMG_URL="$BASE_URL/download/$DMG_NAME"
step "Latest version: $VERSION"
step "Downloading $DMG_URL"
curl -fsSL --retry 3 --retry-delay 2 --max-time 900 "$DMG_URL" -o "$WORK/$DMG_NAME" || fail "download failed: $DMG_URL"

if [ -n "$DMG_SIZE" ]; then
  step "Verifying DMG size"
  ACTUAL_SIZE="$(wc -c < "$WORK/$DMG_NAME" | tr -d ' ')"
  [ "$ACTUAL_SIZE" = "$DMG_SIZE" ] || fail "DMG size mismatch (expected $DMG_SIZE, got $ACTUAL_SIZE)"
fi
if [ -n "$DMG_SHA512" ]; then
  step "Verifying DMG checksum"
  ACTUAL_SHA512="$(openssl dgst -sha512 -binary "$WORK/$DMG_NAME" | openssl base64 -A)"
  [ "$ACTUAL_SHA512" = "$DMG_SHA512" ] || fail "DMG sha512 mismatch"
else
  step "No dmgSha512 in manifest; relying on code signature verification"
fi

step "Mounting DMG"
mkdir -p "$MOUNT_DIR"
hdiutil attach -nobrowse -readonly -noautoopen -mountpoint "$MOUNT_DIR" "$WORK/$DMG_NAME" >/dev/null || fail "could not mount $DMG_NAME"
MOUNTED=1
SRC="$MOUNT_DIR/$APP_NAME.app"
[ -d "$SRC" ] || fail "DMG does not contain $APP_NAME.app"

step "Verifying code signature"
codesign --verify --deep --strict "$SRC" || fail "codesign verification failed"
DETAILS="$(codesign -dv --verbose=2 "$SRC" 2>&1 || true)"
if printf '%s\n' "$DETAILS" | grep -Eq '(^|[[:space:]])flags=.*adhoc|^Signature=adhoc'; then
  fail "refusing ad-hoc signed app"
fi
printf '%s\n' "$DETAILS" | grep -Fqx "Authority=$EXPECTED_AUTHORITY" || fail "unexpected signing authority (expected $EXPECTED_AUTHORITY)"

step "Verifying bundle version"
BUNDLE_VERSION="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$SRC/Contents/Info.plist" 2>/dev/null || true)"
[ -n "$BUNDLE_VERSION" ] || fail "could not read CFBundleShortVersionString from $SRC/Contents/Info.plist"
[ "$BUNDLE_VERSION" = "$VERSION" ] || fail "DMG version $BUNDLE_VERSION does not match latest version $VERSION"

step "Installing to $DEST"
mkdir -p "$DEST_DIR" || fail "cannot create $DEST_DIR"
STAGING="$DEST_DIR/.$APP_NAME.app.staging.$$"
BACKUP="$DEST_DIR/.$APP_NAME.app.backup.$$"
rm -rf "$STAGING" "$BACKUP"
ditto "$SRC" "$STAGING" || { rm -rf "$STAGING"; fail "copy failed"; }
# Re-verify the staged copy so a bundle swapped between verification and
# ditto cannot be installed.
codesign --verify --deep --strict "$STAGING" || { rm -rf "$STAGING"; fail "staged codesign verification failed"; }
STAGING_DETAILS="$(codesign -dv --verbose=2 "$STAGING" 2>&1 || true)"
printf '%s\n' "$STAGING_DETAILS" | grep -Fqx "Authority=$EXPECTED_AUTHORITY" || { rm -rf "$STAGING"; fail "staged bundle authority mismatch (expected $EXPECTED_AUTHORITY)"; }
if [ -e "$DEST" ]; then
  mv "$DEST" "$BACKUP" || { rm -rf "$STAGING"; fail "could not move the existing app aside (permission denied?)"; }
fi
if ! mv "$STAGING" "$DEST"; then
  [ -e "$BACKUP" ] && mv "$BACKUP" "$DEST" || true
  rm -rf "$STAGING"
  fail "could not move app into $DEST_DIR"
fi
rm -rf "$BACKUP"

step "Removing quarantine attribute"
xattr -dr com.apple.quarantine "$DEST" >/dev/null 2>&1 || true

hdiutil detach "$MOUNT_DIR" >/dev/null 2>&1 || true
MOUNTED=0

if [ "$NO_OPEN" != "1" ]; then
  step "Launching $APP_NAME"
  open "$DEST" || true
fi
step "Installed $APP_NAME $VERSION to $DEST"
