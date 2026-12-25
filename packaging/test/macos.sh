#!/bin/sh
# Installs, opens and removes the app of the .dmg in the folder $1.
set -eu
disk=$(mktemp -d)
hdiutil attach -nobrowse -readonly -mountpoint "$disk" "$1"/*.dmg
cp -R "$disk/fluxer-red.app" /Applications/
hdiutil detach "$disk"
codesign --verify --deep --strict /Applications/fluxer-red.app

open /Applications/fluxer-red.app
sleep 15
pgrep -f /Applications/fluxer-red.app
pkill -f /Applications/fluxer-red.app
sleep 2

rm -r /Applications/fluxer-red.app
echo "installed, opened and removed"
