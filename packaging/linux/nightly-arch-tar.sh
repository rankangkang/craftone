#!/usr/bin/env bash
# Stage the Craftone Nightly-only handoff for the Arch packager.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
source_tree="$1"
work="$2"
destination="$3"
basename="$4"
stage="$work/$basename"

mkdir -p "$work"
cp -R "$source_tree" "$stage"
mkdir "$stage/bin/.craftone-nightly"
mv "$stage/bin/craftone" "$stage/bin/.craftone-nightly/craftone"
mv "$stage/bin/craftone-cli" "$stage/bin/.craftone-nightly/craftone-cli"
cp "$here/nightly-arch-launch.sh" "$stage/bin/craftone"
cp "$here/nightly-arch-launch.sh" "$stage/bin/craftone-cli"
chmod 755 "$stage/bin/craftone" "$stage/bin/craftone-cli"

# Leave share/ at the canonical io.github.rankangkang.craftone IDs so arch-package.sh derives
# io.github.rankangkang.craftone.nightly and performs the nightly renames cleanly without double-suffixing.
# Swap the hicolor icon content to the Nightly badge under the canonical name so arch-package.sh
# renames it to io.github.rankangkang.craftone.nightly.png.
app_id=io.github.rankangkang.craftone
if [ -d "$stage/share/icons/hicolor" ]; then
  nightly_icon="$here/../../assets/app-icon/lightcraft-nightly.png"
  if [ -f "$nightly_icon" ]; then
    rm -rf "$stage/share/icons/hicolor"
    mkdir -p "$stage/share/icons/hicolor/256x256/apps"
    install -m644 "$nightly_icon" "$stage/share/icons/hicolor/256x256/apps/$app_id.png"
  fi
fi
tar -C "$work" -czf "$destination/$basename.tar.gz" "$basename"
echo "wrote $destination/$basename.tar.gz"
