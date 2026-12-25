#!/bin/sh
# Builds the .dmg in target/bundle. Needs `rune` (rune-cli) in the PATH. The signature is only a
# local one, so macOS asks for confirmation the first time that a downloaded copy opens.
set -eu
cd "$(dirname "$0")/.."

rune bundle -p fluxo --icon crates/fluxo/assets/fluxo.icns --sign-identity - \
  --category public.app-category.social-networking --format dmg "$@"
