#!/bin/sh
# Installs, opens and removes the .deb of the folder in $1. It is for a container, run as root.
set -eu
apt-get update -qq
DEBIAN_FRONTEND=noninteractive apt-get install -y -qq xvfb xdotool "$1"/fluxer-red_*.deb >/dev/null
# KDE leaves an app dated from 1970 out of its menu.
[ "$(stat -c %Y /usr/share/applications/io.github.horizzon3507.fluxer-red.desktop)" -gt 0 ]

# Without -noreset it starts over when its last client leaves, and turns away an app that is opening.
Xvfb :9 -screen 0 1280x800x24 -noreset &
sleep 2
export DISPLAY=:9
fluxer-red &
app=$!
timeout 60 xdotool search --sync --onlyvisible --class io.github.horizzon3507.fluxer-red
sleep 5
kill -0 "$app"
kill "$app"

apt-get purge -y -qq fluxer-red >/dev/null
[ ! -e /usr/bin/fluxer-red ]
[ ! -e /usr/share/applications/io.github.horizzon3507.fluxer-red.desktop ]
echo "installed, opened and removed"
