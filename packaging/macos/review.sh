#!/usr/bin/env bash
# Local development only. No launches or release signing. The default demo uses
# the per-user temporary directory, even if the checkout is on a removable disk.
# Pass --photos only for acceptance against the existing isolated photo library.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../.."
ROOT="$PWD"
export DIST="$ROOT/target/workspace-release"
export CARGO_TARGET_DIR="$ROOT/target"
export MACOSX_DEPLOYMENT_TARGET=11.0
. "$ROOT/packaging/env.sh"

identity="${LIGHTCRAFT_REVIEW_IDENTITY:--}"
fail() { echo "review: $*" >&2; exit 1; }
[[ "$(uname -s)" == Darwin ]] || fail "macOS required"
[[ "$identity" == - || "$identity" =~ ^[[:xdigit:]]{40}$ ]] || fail "Use the signing certificate fingerprint."
photos=0
from_package=0
for option in "$@"; do
  case "$option" in
    --photos) photos=1 ;;
    --from-package) from_package=1 ;;
    *) fail "Usage: $0 [--from-package] [--photos]" ;;
  esac
done
if [[ "$photos" == 1 ]]; then
  profile="$ROOT/plan/acceptance/review"
  [[ -f "$profile/Review.lclib/catalog.snap" ]] || fail "Review library unavailable."
  location="$DIST/try"
  bundle_id=ai.storyteller.lightcraft.review.shelf
else
  temp="$(getconf DARWIN_USER_TEMP_DIR)"
  [[ -n "$temp" && -d "$temp" && -O "$temp" ]] || fail "User temporary directory unavailable."
  location="${temp%/}/lightcraft-workspace-demo"
  [[ ! -L "$location" ]] || fail "Refusing to use a symlink for the demo."
  profile="$location/profile"
  bundle_id=ai.storyteller.lightcraft.review.demo
fi
dest="$location/LightCraft.app"
mkdir -p "$location" "$profile/config"
lock="$location/.update-lock"
mkdir "$lock" 2>/dev/null || fail "Another review build is in progress or the update lock remains."
trap 'rmdir "$lock"' EXIT
stage="$(mktemp -d "$location/.build.XXXXXXXX")"
cleanup() {
  if [[ -d "$stage/old.app" && ! -e "$dest" ]]; then
    mv "$stage/old.app" "$dest" || { echo "Backup retained in $stage" >&2; return 1; }
  fi
  rm -rf "$stage"
  rmdir "$lock"
}
trap cleanup EXIT
requirement=
[[ ! -L "$dest" ]] || fail "Refusing to replace a symlink."
if [[ -e "$dest" ]]; then
  [[ "$(plutil -extract CFBundleIdentifier raw -o - "$dest/Contents/Info.plist")" == "$bundle_id" ]] ||
    fail "The existing app belongs to another installation."
  codesign --verify --deep --strict "$dest"
  if ! codesign -dv "$dest" 2>&1 | grep '^Signature=adhoc$' >/dev/null; then
    [[ "$identity" != - ]] || fail "Set LIGHTCRAFT_REVIEW_IDENTITY to the existing certificate fingerprint."
    requirement="$(codesign -dr - "$dest" 2>&1 | sed -n 's/^designated => //p')"
    [[ -n "$requirement" ]] || fail "Cannot determine the existing app's signing requirement."
  fi
fi

app="$stage/LightCraft.app"
plist="$app/Contents/Info.plist"
if [[ "$from_package" == 1 ]]; then
  source_app="$DIST/installed/LightCraft.app"
  codesign --verify --strict --deep "$source_app"
  ditto "$source_app" "$app"
else
  arch="$(uname -m)"
  [[ "$arch" != arm64 ]] || arch=aarch64
  target="$arch-apple-darwin"
  cargo build --release --locked -p lightcraft --features lightcraft/heif --target "$target"
  mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources/Licenses"
  cp "$CARGO_TARGET_DIR/$target/release/lightcraft" "$app/Contents/MacOS/LightCraft"
  cp assets/app-icon/lightcraft.icns "$app/Contents/Resources/LightCraft.icns"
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
stamp="$location/.review-inputs"
inputs="$(fingerprint "$app") $(sha256 packaging/macos/entitlements.plist) $identity"
if [[ -d "$dest" && -f "$stamp" && "$(cat "$stamp")" == "$inputs $(fingerprint "$dest")" ]]; then
  echo "Unchanged: $dest"
  exit 0
fi
if [[ "$identity" == - && "$photos" == 1 ]]; then
  warn "Ad-hoc signing: macOS may ask for access again after code changes."
fi
codesign --force --sign "$identity" --options runtime --timestamp=none \
  --entitlements packaging/macos/entitlements.plist "$app"
codesign --verify --deep --strict "$app"
if [[ -n "$requirement" ]]; then
  codesign --verify -R="$requirement" "$app" ||
    fail "The new signature does not match the installed app's identity."
fi
if [[ -d "$dest" ]] && diff -qr "$app" "$dest" >/dev/null; then
  echo "Unchanged: $dest"
else
  if [[ -d "$dest" ]]; then
    mv "$dest" "$stage/old.app"
  fi
  mv "$app" "$dest"
  echo "Updated: $dest"
fi
printf '%s\n' "$inputs $(fingerprint "$dest")" >"$stamp"
