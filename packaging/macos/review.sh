#!/usr/bin/env bash
# Local development only. Keep the demo in one per-user location, independent
# of the checkout, the build directory and the installed release.
# Pass --photos only for acceptance against the existing isolated photo library.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../.."
ROOT="$PWD"
export DIST="$ROOT/target/workspace-release"
export CARGO_TARGET_DIR="$ROOT/target"
. "$ROOT/packaging/env.sh"

fail() { echo "review: $*" >&2; exit 1; }
[[ "$(uname -s)" == Darwin ]] || fail "macOS required"
photos=0
source_mode=release
for option in "$@"; do
  case "$option" in
    --photos) photos=1 ;;
    --debug|--from-debug|--from-package)
      [[ "$source_mode" == release ]] || fail "Select one build source."
      source_mode="$option"
      ;;
    *) fail "Usage: $0 [--debug | --from-debug | --from-package] [--photos]" ;;
  esac
done

# A local opt-in, outside the checkout and build cache. Only the public certificate's
# fingerprint is stored. Never select a key from the keychain by name or by position.
demo="$HOME/Library/Application Support/LightCraft Preview"
pin="$demo/.development-identity"
identity="${LIGHTCRAFT_REVIEW_IDENTITY:-}"
if [[ -e "$pin" || -L "$pin" ]]; then
  [[ -f "$pin" && -O "$pin" && ! -L "$pin" && ! -L "$demo" ]] || fail "Unsafe review signing configuration."
  pinned="$(cat "$pin")"
  [[ "$pinned" =~ ^[[:xdigit:]]{40}$ ]] || fail "Invalid development certificate fingerprint."
  [[ -z "$identity" || "$identity" == "$pinned" ]] || fail "A different signing identity is pinned for local previews."
  identity="$pinned"
fi
identity="${identity:--}"
[[ "$identity" == - || "$identity" =~ ^[[:xdigit:]]{40}$ ]] || fail "Use the signing certificate fingerprint."
if [[ -z "${CRAFT_FONTS_DIR:-}" && -f "$ROOT/target/craft-fonts/fonts/manifest.txt" ]]; then
  export CRAFT_FONTS_DIR="$ROOT/target/craft-fonts"
fi
if [[ "$photos" == 1 ]]; then
  profile="$ROOT/plan/acceptance/review"
  [[ -f "$profile/Review.lclib/catalog.snap" ]] || fail "Review library unavailable."
  location="$DIST/try"
  bundle_id=io.github.rankangkang.craftone.review.shelf
  dest="$location/Craftone.app"
  state="$location"
else
  location="$HOME/Applications"
  profile="$demo"
  dest="$location/Craftone Preview.app"
  state="$profile"
  bundle_id=io.github.rankangkang.craftone.review.demo
fi
[[ ! -L "$location" && ! -L "$profile" ]] || fail "Refusing a symlink for the install or profile directory."
mkdir -p "$location" "$profile/config"
lock="$state/.update-lock"
mkdir "$lock" 2>/dev/null || fail "Another review build is in progress or the update lock remains."
trap 'rmdir "$lock"' EXIT
stage="$(mktemp -d "$location/.build.XXXXXXXX")"
trap 'rm -rf "$stage"; rmdir "$lock"' EXIT

requirement_of() {
  codesign -dr - "$1" 2>&1 | sed -n 's/^designated => //p'
}

check_closed() {
  if /bin/ps -axo comm= | grep -Fx "$dest/Contents/MacOS/Craftone" >/dev/null; then
    fail "Quit $dest before installing a changed build."
  fi
}

requirement=
[[ ! -L "$dest" && ! -L "$dest/Contents" ]] || fail "Refusing to replace a symlink."
if [[ -e "$dest" ]]; then
  [[ "$(plutil -extract CFBundleIdentifier raw -o - "$dest/Contents/Info.plist")" == "$bundle_id" ]] ||
    fail "The existing app belongs to another installation."
  codesign --verify --deep --strict "$dest"
  if ! codesign -dv "$dest" 2>&1 | grep '^Signature=adhoc$' >/dev/null; then
    [[ "$identity" != - ]] || fail "Set LIGHTCRAFT_REVIEW_IDENTITY to the existing certificate fingerprint."
    requirement="$(requirement_of "$dest")"
    [[ -n "$requirement" ]] || fail "Cannot determine the existing app's signing requirement."
  fi
fi

app="$stage/Craftone.app"
plist="$app/Contents/Info.plist"
if [[ "$source_mode" == --from-package ]]; then
  source_app="$DIST/installed/Craftone.app"
  codesign --verify --strict --deep "$source_app"
  [[ "$(plutil -extract CFBundleIdentifier raw -o - "$source_app/Contents/Info.plist")" == io.github.rankangkang.craftone ]] ||
    fail "Expected the packaged Craftone app."
  ditto "$source_app" "$app"
else
  if [[ "$source_mode" == --debug || "$source_mode" == --from-debug ]]; then
    if [[ "$source_mode" == --debug ]]; then
      cargo build --locked -p lightcraft --features lightcraft/heif
    fi
    binary="$CARGO_TARGET_DIR/debug/craftone"
    [[ -f "$binary" && -x "$binary" && ! -L "$binary" ]] || fail "Build the desktop app first."
  else
    export MACOSX_DEPLOYMENT_TARGET=11.0
    arch="$(uname -m)"
    [[ "$arch" != arm64 ]] || arch=aarch64
    target="$arch-apple-darwin"
    cargo build --release --locked -p lightcraft --features lightcraft/heif --target "$target"
    binary="$CARGO_TARGET_DIR/$target/release/craftone"
  fi
  mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources/Licenses"
  cp "$binary" "$app/Contents/MacOS/Craftone"
  cp assets/app-icon/lightcraft.icns "$app/Contents/Resources/Craftone.icns"
  copy_docs "$app/Contents/Resources/Licenses"
  printf 'APPL????' >"$app/Contents/PkgInfo"
  sed -e "s/@VERSION@/$VERSION/g" -e "s/@SHORT_VERSION@/${VERSION%%-*}/g" \
    -e "s/@BUILD_SHA@/${LIGHTCRAFT_BUILD_SHA:-unknown}/g" packaging/macos/Info.plist.in >"$plist"
fi
plutil -replace CFBundleIdentifier -string "$bundle_id" "$plist"
plutil -insert LSEnvironment -dictionary "$plist"
plutil -insert LSEnvironment.LIGHTCRAFT_CONFIG_DIR -string "$profile/config" "$plist"
plutil -insert LSEnvironment.LIGHTCRAFT_LIBRARY -string "$profile/Review.lclib" "$plist"
if [[ "$photos" == 0 ]]; then
  plutil -replace CFBundleName -string "Craftone Preview" "$plist"
  plutil -replace CFBundleDisplayName -string "Craftone Preview" "$plist"
  # Building the menu also probes connected volumes for DCIM directories.
  # Limit the demo to its own mount parent, including before the first import.
  mkdir -p "$profile/devices"
  plutil -insert LSEnvironment.LIGHTCRAFT_DEVICE_ROOTS -string "$profile/devices" "$plist"
fi
plutil -lint "$plist" >/dev/null

# Avoid even asking the signing service when the inputs and installed app are unchanged.
fingerprint() {
  (cd "$1" && find Contents -type f -print | LC_ALL=C sort | while IFS= read -r item; do
    shasum -a 256 "$item"
  done) | shasum -a 256 | cut -d' ' -f1
}
stamp="$state/.review-inputs"
inputs="$(fingerprint "$app") $(sha256 packaging/macos/entitlements.plist) $identity"
if [[ -d "$dest" && -f "$stamp" && "$(cat "$stamp")" == "$inputs $(fingerprint "$dest")" ]]; then
  echo "Unchanged: $dest"
  exit 0
fi
check_closed
if [[ -f "$pin" ]]; then
  /usr/bin/security find-identity -v -p codesigning |
    awk -v id="$identity" '$2 == id && /"Apple Development: / { found=1 } END { exit !found }' ||
    fail "The pinned Apple Development identity is unavailable. The installed app was not changed."
elif [[ "$identity" == - ]]; then
  warn "Ad-hoc signing: macOS may ask for access again after code changes."
fi
codesign --force --sign "$identity" --options runtime --timestamp=none \
  --entitlements packaging/macos/entitlements.plist "$app"
codesign --verify --deep --strict "$app"
if [[ -n "$requirement" ]]; then
  # Both versions must recognize the other before the installed bundle changes.
  next_requirement="$(requirement_of "$app")"
  if [[ -z "$next_requirement" ]] ||
      ! codesign --verify -R="$requirement" "$app" ||
      ! codesign --verify -R="$next_requirement" "$dest"; then
    fail "The signing requirements of the two builds are incompatible."
  fi
fi

# Keep the outer .app directory (including its Finder file ID) across builds.
# macOS swaps both Contents directories at once. Keep the previous signed copy
# until the final path verifies, even if the update is interrupted.
exchange() {
  python3 - "$app/Contents" "$dest/Contents" <<'PYTHON'
import ctypes
import os
import sys
rename = ctypes.CDLL(None, use_errno=True).renamex_np
rename.argtypes = (ctypes.c_char_p, ctypes.c_char_p, ctypes.c_uint)
if rename(os.fsencode(sys.argv[1]), os.fsencode(sys.argv[2]), 2):  # RENAME_SWAP
    error = ctypes.get_errno()
    raise OSError(error, os.strerror(error))
PYTHON
}
if [[ -d "$dest" ]] && diff -qr "$app" "$dest" >/dev/null; then
  echo "Unchanged: $dest"
else
  check_closed
  if [[ -d "$dest" ]]; then
    trap 'echo "Review staging retained at $stage" >&2; rmdir "$lock"' EXIT
    exchange
    if ! codesign --verify --strict --deep "$dest"; then
      exchange || fail "Could not restore the earlier build. It is in $stage."
      fail "Verification failed. The earlier build was restored."
    fi
    trap 'rm -rf "$stage"; rmdir "$lock"' EXIT
  else
    mv "$app" "$dest"
    codesign --verify --strict --deep "$dest"
  fi
  echo "Updated: $dest"
fi
printf '%s\n' "$inputs $(fingerprint "$dest")" >"$stage/stamp"
mv -f "$stage/stamp" "$stamp"
