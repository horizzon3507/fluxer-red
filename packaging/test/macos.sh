#!/bin/sh
# Installs, opens and removes the app of the .dmg in the folder $1.
set -eu
disk=$(mktemp -d)
hdiutil attach -nobrowse -readonly -mountpoint "$disk" "$1"/*.dmg
cp -R "$disk/Fluxo.app" /Applications/
hdiutil detach "$disk"
codesign --verify --deep --strict /Applications/Fluxo.app

open /Applications/Fluxo.app
sleep 15
pgrep -f /Applications/Fluxo.app
pkill -f /Applications/Fluxo.app
sleep 2

rm -r /Applications/Fluxo.app
echo "installed, opened and removed"
