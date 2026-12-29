#!/bin/sh
# Builds the .tar.gz and the .deb in target/bundle. Needs `rune` (rune-cli) in the PATH.
set -eu
cd "$(dirname "$0")/.."

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
rune bundle -p fluxer-red --icon crates/fluxer-red/assets/fluxer-red.svg \
  --category "Network;InstantMessaging" --format tar-gz,deb --out-dir "$work/out"

# Rune dates the files from 1970, and KDE leaves an app with that date out of its menu.
tar=$(ls "$work"/out/fluxer-red-linux-*.tar.gz)
tar -xzpmf "$tar" -C "$work"
tar -czf "$tar" --owner=0 --group=0 -C "$work" "$(basename "$tar" .tar.gz)"

# Rune leaves out what the app needs, and most of it is only looked for once the app is open.
deb=$(ls "$work"/out/fluxer-red_*.deb)
tree=$work/deb
dpkg-deb -R "$deb" "$tree"
find "$tree" -exec touch {} +
glibc=$(objdump -T "$tree/usr/bin/fluxer-red" | grep -o 'GLIBC_2[0-9.]*' | sort -Vu | tail -1)
sed -i -e "s/^Section: .*/Section: net/" \
  -e "s/^Maintainer: .*/Maintainer: horizzon3507 <148660626+horizzon3507@users.noreply.github.com>/" \
  -e "s/^Description: .*/Description: Unofficial desktop client for Fluxer/" \
  -e "/^Maintainer: /a Depends: libc6 (>= ${glibc#GLIBC_}), libgcc-s1, libfontconfig1, libvulkan1, libwayland-client0, libx11-6, libxcb1, libxkbcommon0, libxkbcommon-x11-0\nRecommends: gnome-keyring | kwalletmanager, mesa-vulkan-drivers | vulkan-icd, xdg-desktop-portal\nSuggests: speech-dispatcher\nHomepage: https://github.com/horizzon3507/fluxer-red" \
  "$tree/DEBIAN/control"
dpkg-deb --root-owner-group -b "$tree" "$deb"

# A .deb of an older version would be in the way of the new one.
mkdir -p target/bundle
rm -f target/bundle/fluxer-red_*.deb
mv "$work"/out/*.deb "$work"/out/*.tar.gz target/bundle
