#!/bin/sh
# Builds both Arch packages, then installs, opens and removes each one. It is for a container, run as
# root in the repository, with the .tar.gz of packaging/linux.sh in the folder in $1.
set -eu
pacman -Syu --noconfirm --needed git pacman-contrib xorg-server-xvfb xdotool >/dev/null
useradd -m builder
echo 'builder ALL=(ALL) NOPASSWD: ALL' >/etc/sudoers.d/builder
work=/home/builder
git clone -q --bare "file://$PWD" "$work/fluxer-red.git"
cp -r packaging/aur packaging/aur-bin "$work"
# This commit, and not the one GitHub has.
sed -i "s|git+\$url.git|git+file://$work/fluxer-red.git|" "$work/aur/PKGBUILD"
version=$(sed -n 's/^pkgver=//p' packaging/aur-bin/PKGBUILD)
cp "$1/fluxer-red-linux-x86_64.tar.gz" "$work/aur-bin/fluxer-red-$version.tar.gz"
chown -R builder "$work"

# Without -noreset it starts over when its last client leaves, and turns away an app that is opening.
Xvfb :9 -screen 0 1280x800x24 -noreset &
export DISPLAY=:9
for recipe in aur aur-bin; do
  cd "$work/$recipe"
  if [ "$recipe" = aur-bin ]; then
    su builder -c updpkgsums
  fi
  su builder -c 'makepkg -s --noconfirm --nobuild'
  start=$(date +%s)
  su builder -c 'makepkg --noextract --noconfirm'
  echo "$recipe: built in $(($(date +%s) - start)) s"
  ls -l ./*.pkg.tar.*
  pacman -U --noconfirm ./*.pkg.tar.*

  fluxer-red &
  app=$!
  timeout 60 xdotool search --sync --onlyvisible --class io.github.horizzon3507.fluxer-red
  sleep 5
  kill -0 "$app"
  kill "$app"

  pacman -R --noconfirm "$(pacman -Qqo /usr/bin/fluxer-red)"
  [ ! -e /usr/bin/fluxer-red ]
  [ ! -e /usr/share/applications/io.github.horizzon3507.fluxer-red.desktop ]
  echo "$recipe: installed, opened and removed"
done
