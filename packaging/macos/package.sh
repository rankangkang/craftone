#!/usr/bin/env bash
# Build, sign and (optionally) notarize the macOS release artifacts:
#
#   $DIST/craftone-<version>-macos-<arch>.dmg          Craftone.app on a drag-to-Applications DMG
#                                                       (with craftone-cli inside, beside the app)
#   $DIST/craftone-cli-<version>-macos-<arch>.zip      the headless CLI on its own
#
# Usage: packaging/macos/package.sh [--arch universal|aarch64|x86_64] [--skip-build]
# Fonts: use CRAFT_FONTS_DIR or ../craft-fonts; download the pinned checkout if absent.
#
# Signing (env):
#   MACOS_SIGN_IDENTITY   codesign identity (name or SHA-1). Default "-" = ad-hoc (local testing;
#                         Gatekeeper will reject the result on other Macs). In CI, import-cert.sh sets it.
#   MACOS_KEYCHAIN        keychain holding the identity (optional)
# Notarization (env; a real identity plus either an App Store Connect API key or Apple ID):
#   ASC API key: APPLE_API_KEY_ID, APPLE_API_ISSUER_ID, and APPLE_API_KEY_P8 (raw or base64 .p8)
#                or APPLE_API_KEY_PATH (path to .p8 file)
#   Apple ID:    APPLE_ID, APPLE_PASSWORD (app-specific password), APPLE_TEAM_ID
set -euo pipefail
# shellcheck source=../env.sh
. "$(dirname "${BASH_SOURCE[0]}")/../env.sh"
HERE="$ROOT/packaging/macos"

ARCH=universal
SKIP_BUILD=0
while [[ $# -gt 0 ]]; do
  case "$1" in
    --arch) ARCH="$2"; shift 2 ;;
    --skip-build) SKIP_BUILD=1; shift ;;
    -h | --help) sed -n '2,16p' "$0"; exit 0 ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done
case "$ARCH" in
  universal) TARGETS=(aarch64-apple-darwin x86_64-apple-darwin) ;;
  aarch64) TARGETS=(aarch64-apple-darwin) ;;
  x86_64) TARGETS=(x86_64-apple-darwin) ;;
  *) echo "unknown --arch $ARCH" >&2; exit 2 ;;
esac

# Keep in sync with LSMinimumSystemVersion in Info.plist.in.
export MACOSX_DEPLOYMENT_TARGET=11.0
IDENTITY="${MACOS_SIGN_IDENTITY:--}"
SHORT_VERSION="${VERSION%%-*}"
WORK="$CARGO_TARGET_DIR/macos-package"
APP="$WORK/Craftone.app"
DMG="$DIST/craftone-$VERSION-macos-$ARCH.dmg"
CLI_ZIP="$DIST/craftone-cli-$VERSION-macos-$ARCH.zip"

NOTARIZE=0
NOTARIZE_MODE=""
NOTARY_TMP=""
NOTARY_KEY_FILE=""
NOTARY_AUTH_ARGS=()
cleanup_notary() {
  if [[ -n "$NOTARY_TMP" ]]; then rm -rf -- "$NOTARY_TMP"; fi
}
trap cleanup_notary EXIT

if [[ "$IDENTITY" = "-" ]]; then
  warn "macOS: ad-hoc signing (no MACOS_SIGN_IDENTITY); artifacts are not notarized"
elif [[ -n "${APPLE_API_KEY_ID:-}" ]] && [[ -n "${APPLE_API_ISSUER_ID:-}" ]] && [[ -n "${APPLE_API_KEY_PATH:-}${APPLE_API_KEY_P8:-}" ]]; then
  NOTARIZE=1
  NOTARIZE_MODE="api-key"
elif [[ -n "${APPLE_ID:-}" ]] && [[ -n "${APPLE_PASSWORD:-}" ]] && [[ -n "${APPLE_TEAM_ID:-}" ]]; then
  NOTARIZE=1
  NOTARIZE_MODE="apple-id"
else
  warn "macOS: notarization credentials incomplete; signed but not notarized"
fi

echo "==> Craftone $VERSION for macOS ($ARCH), identity: $IDENTITY, notarize: $NOTARIZE${NOTARIZE_MODE:+ ($NOTARIZE_MODE)}"

# ---- build -------------------------------------------------------------------------------------
if [[ "$SKIP_BUILD" = 0 ]]; then
  # shellcheck source=../fonts.sh
  . "$ROOT/packaging/fonts.sh"
  prepare_fonts
  args=()
  for t in "${TARGETS[@]}"; do args+=(--target "$t"); done
  (cd "$ROOT" && cargo build --release --locked -p lightcraft -p lightcraft-cli --features lightcraft/heif,lightcraft-cli/heif "${args[@]}")
fi

rm -rf "$WORK"
mkdir -p "$WORK/bin"
case "$ARCH" in
  universal) want_archs="arm64 x86_64" ;;
  aarch64)   want_archs="arm64" ;;
  x86_64)    want_archs="x86_64" ;;
esac
for bin in craftone craftone-cli; do
  inputs=()
  for t in "${TARGETS[@]}"; do inputs+=("$CARGO_TARGET_DIR/$t/release/$bin"); done
  if [[ "${#inputs[@]}" -eq 1 ]]; then
    cp "${inputs[0]}" "$WORK/bin/$bin"
  else
    lipo -create -output "$WORK/bin/$bin" "${inputs[@]}"
  fi
  lipo -info "$WORK/bin/$bin"
  have_archs="$(lipo -archs "$WORK/bin/$bin" | tr ' ' '\n' | awk 'NF' | sort | paste -sd ' ' -)"
  if [[ "$have_archs" != "$want_archs" ]]; then
    echo "error: $bin architectures mismatch (want: $want_archs, has: $have_archs)" >&2
    exit 1
  fi
done

# ---- signing helpers ---------------------------------------------------------------------------
sign() {
  # Hardened runtime + secure timestamp for a real identity; ad-hoc can't be timestamped.
  local ts=(--timestamp)
  [[ "$IDENTITY" = "-" ]] && ts=(--timestamp=none)
  local kc=()
  [[ -n "${MACOS_KEYCHAIN:-}" ]] && kc=(--keychain "$MACOS_KEYCHAIN")
  codesign --force --sign "$IDENTITY" ${kc[@]+"${kc[@]}"} "${ts[@]}" "$@"
}

# `stapler staple` and `stapler validate` both fetch the ticket from Apple's CloudKit, and a dropped
# connection there (NSURLErrorDomain -1005, "Error 68") fails them although notarization worked.
# Both are idempotent, so retry with a pause; a missing or bad ticket still fails every try.
stapler_retry() {
  local try
  for try in 1 2 3 4; do
    xcrun stapler "$1" "$2" && return 0
    [[ "$try" = 4 ]] && break
    echo "stapler $1 failed (try $try of 4); retrying in $((try * 20)) s" >&2
    sleep $((try * 20))
  done
  echo "error: stapler $1 $(basename "$2") failed 4 times" >&2
  exit 1
}

setup_notary_auth() {
  if [[ "$NOTARIZE_MODE" = "api-key" ]]; then
    if [[ -n "${APPLE_API_KEY_PATH:-}" ]]; then
      [[ -f "$APPLE_API_KEY_PATH" && -r "$APPLE_API_KEY_PATH" ]] || {
        echo "error: APPLE_API_KEY_PATH is not a readable file" >&2
        exit 1
      }
      NOTARY_KEY_FILE="$APPLE_API_KEY_PATH"
    else
      if [[ -z "$NOTARY_TMP" ]]; then
        NOTARY_TMP="$(umask 077 && mktemp -d "${RUNNER_TEMP:-${TMPDIR:-/tmp}}/craftone-notary.XXXXXX")"
      fi
      NOTARY_KEY_FILE="$NOTARY_TMP/AuthKey.p8"
      if printf '%s' "$APPLE_API_KEY_P8" | grep -q 'BEGIN PRIVATE KEY'; then
        (umask 077 && printf '%s\n' "$APPLE_API_KEY_P8" >"$NOTARY_KEY_FILE")
      else
        (umask 077 && printf '%s' "$APPLE_API_KEY_P8" | tr -d '[:space:]' | base64 --decode >"$NOTARY_KEY_FILE")
      fi
      if ! grep -q 'BEGIN PRIVATE KEY' "$NOTARY_KEY_FILE" || ! grep -q 'END PRIVATE KEY' "$NOTARY_KEY_FILE"; then
        echo "error: APPLE_API_KEY_P8 did not decode to a valid PKCS#8 private key" >&2
        exit 1
      fi
    fi
    NOTARY_AUTH_ARGS=(--key "$NOTARY_KEY_FILE" --key-id "$APPLE_API_KEY_ID" --issuer "$APPLE_API_ISSUER_ID")
  else
    NOTARY_AUTH_ARGS=(--apple-id "$APPLE_ID" --password "$APPLE_PASSWORD" --team-id "$APPLE_TEAM_ID")
  fi
}

notarize() {
  local file="$1" out id status
  if [[ "${#NOTARY_AUTH_ARGS[@]}" -eq 0 ]]; then setup_notary_auth; fi
  echo "==> notarizing $(basename "$file") (this can take a few minutes)"
  out="$(xcrun notarytool submit "$file" "${NOTARY_AUTH_ARGS[@]}" \
    --wait --timeout 1h --output-format json)" || true
  echo "$out"
  id="$(printf '%s' "$out" | plutil -extract id raw -o - - 2>/dev/null || true)"
  status="$(printf '%s' "$out" | plutil -extract status raw -o - - 2>/dev/null || true)"
  if [[ "$status" != "Accepted" ]]; then
    if [[ -n "$id" ]]; then
      xcrun notarytool log "$id" "${NOTARY_AUTH_ARGS[@]}" || true
    fi
    echo "error: notarization of $(basename "$file") failed (status: ${status:-unknown})" >&2
    exit 1
  fi
}

# ---- Craftone.app ----------------------------------------------------------------------------
echo "==> assembling $APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
# Executable and icon carry the display name (CFBundleExecutable / CFBundleIconFile).
cp "$WORK/bin/craftone" "$APP/Contents/MacOS/Craftone"
# The CLI rides in the bundle too: ArtCraft Launcher offers Craftone to AI agents only when it
# finds `craftone-cli` beside the app's executable, and `craftone-cli mcp` opens the app from
# there. The CLI zip below still ships it on its own.
cp "$WORK/bin/craftone-cli" "$APP/Contents/MacOS/craftone-cli"
cp "$ROOT/assets/app-icon/lightcraft.icns" "$APP/Contents/Resources/Craftone.icns"
sed -e "s/@VERSION@/$VERSION/g" -e "s/@SHORT_VERSION@/$SHORT_VERSION/g" \
  -e "s/@BUILD_SHA@/${LIGHTCRAFT_BUILD_SHA:-unknown}/g" \
  "$HERE/Info.plist.in" >"$APP/Contents/Info.plist"
plutil -lint "$APP/Contents/Info.plist"
printf 'APPL????' >"$APP/Contents/PkgInfo"
# Licences (and the craft-fonts font licences when built with CRAFT_FONTS_DIR) inside the bundle.
mkdir -p "$APP/Contents/Resources/Licenses"
copy_docs "$APP/Contents/Resources/Licenses"

# Remove inherited build-time extended attributes BEFORE code signing.
# Never repair, re-sign or strip metadata from the published release after signing.
xattr -cr "$APP"

# Sign inside-out: nested code first, then the bundle itself (no --deep on the final signature).
# The nested code is the CLI and the main executable; frameworks/helpers would be signed here too.
# Same entitlements as the app and the CLI zip: `addToPhotos` sends Apple Events to Photos.
sign --options runtime --entitlements "$HERE/entitlements.plist" "$APP/Contents/MacOS/craftone-cli"
sign --options runtime --entitlements "$HERE/entitlements.plist" "$APP/Contents/MacOS/Craftone"
sign --options runtime --entitlements "$HERE/entitlements.plist" "$APP"
codesign --verify --strict --deep --verbose=2 "$APP"

if [[ "$NOTARIZE" = 1 ]]; then
  ditto -c -k --keepParent "$APP" "$WORK/Craftone-notarize.zip"
  notarize "$WORK/Craftone-notarize.zip"
  stapler_retry staple "$APP"
  stapler_retry validate "$APP"
  spctl --assess --type execute -vvv "$APP"
fi

# ---- DMG ---------------------------------------------------------------------------------------
echo "==> building $DMG"
STAGE="$WORK/dmg"
mkdir -p "$STAGE"
ditto "$APP" "$STAGE/Craftone.app"
ln -s /Applications "$STAGE/Applications"
# Finder window layout: background, icon size and positions (packaging/macos/dmg/README.md).
mkdir -p "$STAGE/.background"
cp "$HERE/dmg/background.tiff" "$STAGE/.background/background.tiff"
cp "$HERE/dmg/dmg-layout.DS_Store" "$STAGE/.DS_Store"
rm -f "$DMG"
# hdiutil makehybrid -hfs injects FinderInfo metadata into the signed app.
# create -srcfolder preserves the signed app and the existing .DS_Store layout.
# hdiutil may transiently return "Resource busy" on CI; retry boundedly.
hdiutil_retry() {
  local verb="$1" attempt
  for attempt in 1 2 3 4 5; do
    if hdiutil "$@"; then
      return 0
    fi
    if [[ "$attempt" = 5 ]]; then
      echo "error: hdiutil $verb failed after five attempts" >&2
      return 1
    fi
    warn "hdiutil $verb attempt $attempt failed; retrying"
    sleep $((attempt * 10))
  done
}
hdiutil_retry create -srcfolder "$STAGE" -volname "Craftone" -fs HFS+ -format UDZO \
  -imagekey zlib-level=9 -ov "$DMG"
sign "$DMG"
codesign --verify --strict --verbose=2 "$DMG"

# Verification must use the FINISHED image (and a normal ditto-installed copy).
# Signatures of the DMG container alone do not validate the bundle in the image.
verify_dmg_app() {
  local mount="$WORK/dmg-verify-mount" copy="$WORK/dmg-verify-copy" rc=0
  mkdir -p "$mount" "$copy"
  if ! hdiutil_retry attach -readonly -nobrowse -noautoopen -mountpoint "$mount" "$DMG" >/dev/null; then
    echo "error: unable to mount finished $DMG" >&2
    hdiutil detach "$mount" >/dev/null 2>&1 || true
    return 1
  fi
  echo "==> strict codesign of Craftone.app in finished DMG"
  codesign --verify --deep --strict --verbose=2 "$mount/Craftone.app" || rc=1
  if [[ "$rc" = 0 ]]; then
    ditto "$mount/Craftone.app" "$copy/Craftone.app" || rc=1
  fi
  if [[ "$rc" = 0 ]]; then
    echo "==> strict codesign of Craftone.app after ditto install-copy"
    codesign --verify --deep --strict --verbose=2 "$copy/Craftone.app" || rc=1
  fi
  if [[ "$rc" = 0 ]] && [[ "$NOTARIZE" = 1 ]]; then
    spctl --assess --type execute -vvv "$copy/Craftone.app" || rc=1
  fi
  if [[ "$rc" != 0 ]]; then
    echo "error: published-image app verification failed; reject $DMG" >&2
    xattr -lr "$mount/Craftone.app" >&2 || true
  fi
  if ! hdiutil_retry detach "$mount" >/dev/null; then
    echo "error: could not detach verification mount" >&2
    rc=1
  fi
  rm -rf "$copy"
  return "$rc"
}
verify_dmg_app
if [[ "$NOTARIZE" = 1 ]]; then
  notarize "$DMG"
  stapler_retry staple "$DMG"
  stapler_retry validate "$DMG"
  spctl --assess --type open --context context:primary-signature -vvv "$DMG"
fi

# ---- CLI ---------------------------------------------------------------------------------------
echo "==> building $CLI_ZIP"
CLI_DIR="$WORK/craftone-cli-$VERSION-macos-$ARCH"
mkdir -p "$CLI_DIR"
cp "$WORK/bin/craftone-cli" "$CLI_DIR/"
copy_docs "$CLI_DIR"
# Same entitlements as the app: `--opt addToPhotos=true` / `app.export {addToPhotos}` send Apple
# Events to Photos through osascript too (macOS asks about the app that started the CLI, usually
# the terminal).
sign --options runtime --entitlements "$HERE/entitlements.plist" "$CLI_DIR/craftone-cli"
codesign --verify --strict --verbose=2 "$CLI_DIR/craftone-cli"
rm -f "$CLI_ZIP"
ditto -c -k --keepParent "$CLI_DIR" "$CLI_ZIP"
# A bare Mach-O can't carry a stapled ticket; Gatekeeper looks the notarization up online.
if [[ "$NOTARIZE" = 1 ]]; then notarize "$CLI_ZIP"; fi

HOST_ARCH="$(uname -m)"
if [[ "$ARCH" = universal || ( "$ARCH" = aarch64 && "$HOST_ARCH" = arm64 ) || ( "$ARCH" = x86_64 && "$HOST_ARCH" = x86_64 ) ]]; then
  "$WORK/bin/craftone-cli" --version
elif [[ "$ARCH" = x86_64 ]] && arch -x86_64 /usr/bin/true 2>/dev/null; then
  arch -x86_64 "$WORK/bin/craftone-cli" --version
else
  warn "macOS: skipped craftone-cli --version (cannot execute $ARCH binary on $HOST_ARCH host without Rosetta)"
fi
echo "==> done"
ls -lh "$DMG" "$CLI_ZIP"
