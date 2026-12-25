#!/bin/sh
# Builds the .dmg in target/bundle. Needs `rune` (rune-cli) in the PATH. The signature is only a
# local one, so macOS asks for confirmation the first time that a downloaded copy opens.
set -eu
cd "$(dirname "$0")/.."

rune bundle -p fluxo --icon crates/fluxo/assets/fluxo.icns --sign-identity - \
  --category public.app-category.social-networking --format app "$@"

# The app beside a link to the folder where it goes.
disk=$(mktemp -d)
trap 'rm -rf "$disk"' EXIT
cp -R target/bundle/Fluxo.app "$disk"
ln -s /Applications "$disk/Applications"
hdiutil create -volname Fluxo -srcfolder "$disk" -ov -format UDZO "target/bundle/fluxo-macos-$(uname -m).dmg"
