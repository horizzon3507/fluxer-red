#!/bin/sh
# Builds the .dmg in target/bundle. Needs `rune` (rune-cli) in the PATH. The signature is only a
# local one, so macOS asks for confirmation the first time that a downloaded copy opens.
set -eu
cd "$(dirname "$0")/.."

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
rune bundle -p fluxer-red --icon crates/fluxer-red/assets/fluxer-red.icns --sign-identity - \
  --category public.app-category.social-networking --format app --out-dir "$work/out"

# The app beside a link to the folder where it goes.
mkdir -p "$work/disk" target/bundle
cp -R "$work/out/fluxer-red.app" "$work/disk"
ln -s /Applications "$work/disk/Applications"
hdiutil create -volname fluxer-red -srcfolder "$work/disk" -ov -format UDZO target/bundle/fluxer-red-macos-aarch64.dmg
