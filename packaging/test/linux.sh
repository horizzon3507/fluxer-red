#!/bin/sh
# Installs, opens and removes the .deb of the folder in $1. It is for a container, run as root.
set -eu
apt-get update -qq
DEBIAN_FRONTEND=noninteractive apt-get install -y -qq xvfb xdotool "$1"/fluxo_*.deb >/dev/null

Xvfb :9 -screen 0 1280x800x24 &
sleep 2
export DISPLAY=:9
fluxo &
app=$!
timeout 60 xdotool search --sync --onlyvisible --class io.github.horizzon3507.fluxo
sleep 5
kill -0 "$app"
kill "$app"

apt-get purge -y -qq fluxo >/dev/null
[ ! -e /usr/bin/fluxo ]
[ ! -e /usr/share/applications/io.github.horizzon3507.fluxo.desktop ]
echo "installed, opened and removed"
