#!/bin/sh
# Builds the .dmg in target/bundle. Needs `rune` (rune-cli) in the PATH. The signature is only a
# local one, so macOS asks for confirmation the first time that a downloaded copy opens.
set -eu
cd "$(dirname "$0")/.."

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
rune bundle -p fluxo --icon crates/fluxo/assets/fluxo.icns --sign-identity - \
  --category public.app-category.social-networking --format app --out-dir "$work/out"

# The app beside a link to the folder where it goes.
mkdir -p "$work/disk" target/bundle
cp -R "$work/out/Fluxo.app" "$work/disk"
ln -s /Applications "$work/disk/Applications"
hdiutil create -volname Fluxo -srcfolder "$work/disk" -ov -format UDZO target/bundle/fluxo-macos-aarch64.dmg
