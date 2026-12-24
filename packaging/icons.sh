#!/usr/bin/env bash
# Regenerate every app icon file from the approved Craftone graphite master.
#
# Needs: rsvg-convert (librsvg). On macOS, iconutil also writes the
# .icns. The outputs are committed, so building and packaging never need these tools.
#
#   packaging/icons.sh
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DIR="$ROOT/assets/app-icon"
SVG="$ROOT/docs/brand/craftone-icon-graphite.svg"
cp "$SVG" "$DIR/lightcraft.svg"
cp "$SVG" "$DIR/lightcraft-small.svg"
ID="io.github.rankangkang.craftone"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

command -v rsvg-convert >/dev/null || { echo "error: rsvg-convert not found (brew install librsvg)" >&2; exit 1; }

# The SVG is the full-bleed 1024 tile. Windows and Linux use it as is, so the dial reads at
# 16-48 px. macOS icons follow Apple's grid: an 824/1024 body with a transparent margin, made by
# widening the viewBox (1024 / 0.805 = 1272, so 124 units each side).
MAC="$TMP/macos.svg"
sed 's/viewBox="0 0 1024 1024"/viewBox="-124 -124 1272 1272"/' "$SVG" >"$MAC"
grep -q 'viewBox="-124 -124 1272 1272"' "$MAC" || { echo "error: unexpected viewBox in $SVG" >&2; exit 1; }

render() {
  local src="$1" size="$2" out="$3"
  rsvg-convert -w "$size" -h "$size" "$src" -o "$out" </dev/null
}

render "$SVG" 1024 "$DIR/lightcraft-1024.png"
# Runtime window/Dock icon on macOS (embedded by apps/lightcraft/src/main.rs).
render "$MAC" 512 "$DIR/lightcraft-macos-512.png"

# Linux hicolor theme (also the runtime window icon on Windows and Linux: 256x256).
for s in 16 24 32 48 64 128 256 512; do
  mkdir -p "$DIR/hicolor/${s}x${s}/apps"
  render "$SVG" "$s" "$DIR/hicolor/${s}x${s}/apps/$ID.png"
done
mkdir -p "$DIR/hicolor/scalable/apps"
cp "$DIR/lightcraft-small.svg" "$DIR/hicolor/scalable/apps/$ID.svg"

# Windows .ico.
ICO_PNGS=()
for s in 16 20 24 32 40 48 64 128 256; do
  render "$SVG" "$s" "$TMP/ico-$s.png"
  ICO_PNGS+=("$TMP/ico-$s.png")
done
(cd "$ROOT" && cargo run -q -p xtask -- ico "$DIR/lightcraft.ico" "${ICO_PNGS[@]}")

# macOS .icns.
if command -v iconutil >/dev/null; then
  SET="$TMP/lightcraft.iconset"
  mkdir -p "$SET"
  for s in 16 32 128 256 512; do
    render "$MAC" "$s" "$SET/icon_${s}x${s}.png"
    render "$MAC" $((s * 2)) "$SET/icon_${s}x${s}@2x.png"
  done
  iconutil -c icns -o "$DIR/lightcraft.icns" "$SET"
else
  echo "warning: iconutil not found (macOS only); lightcraft.icns not regenerated" >&2
fi
echo "icons written to $DIR"
