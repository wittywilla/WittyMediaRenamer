#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Copyright (C) 2026 WittyWilla and contributors
# Tries packages in fresh copies of the systems they are for, side by side: installs each, asks for its version, opens
# the window with nothing on the system but what the package asked for, takes a picture, and removes it again.
#
#   packaging/linux/try.sh <folder with the packages> <new folder for pictures and logs> <image=package> ...
#
# Needs docker, Xvfb and ImageMagick. An image can carry its processor: linux/386:debian:13=debian
set -uo pipefail
PACKAGES="$(cd "${1:?}" && pwd)"; mkdir -p "${2:?}"; OUT="$(cd "$2" && pwd)"; shift 2

inside='
set -e
f=$(ls /p/*-linux-$ARCH-$NAME.*)
echo "Installing $f"
case $NAME in
  debian|ubuntu) export DEBIAN_FRONTEND=noninteractive; apt-get update -qq; apt-get install -y -qq --no-install-recommends "$f" >/dev/null; remove="apt-get purge -y -qq wittymediarenamer" ;;
  fedora) dnf install -y -q --setopt=install_weak_deps=False "$f" >/dev/null; remove="dnf remove -y -q wittymediarenamer" ;;
  opensuse) zypper -q --non-interactive --no-gpg-checks install --no-recommends --allow-unsigned-rpm "$f" >/dev/null; remove="zypper -q --non-interactive remove wittymediarenamer" ;;
  arch) pacman -Syu --noconfirm --needed >/dev/null; pacman -U --noconfirm "$f" >/dev/null; remove="pacman -R --noconfirm wittymediarenamer" ;;
esac
wittymediarenamer --version
mkdir -p /films; : > "/films/night.of.the.living.dead.1968.720p.mkv"
wittymediarenamer rename --offline /films
if [ -n "${DISPLAY:-}" ]; then
  wittymediarenamer & app=$!
  sleep 12
  kill -0 $app || { echo "The window closed by itself"; exit 1; }
  touch /out/$SHOT.ready
  until [ -s /out/$SHOT.png ]; do sleep 1; done
  kill $app; wait $app 2>/dev/null || true
fi
test -d /root/.local/share/wittymediarenamer
$remove >/dev/null
! command -v wittymediarenamer
test ! -e /usr/lib/wittymediarenamer
test -d /root/.local/share/wittymediarenamer
echo "All good"
'

try() {
  local n="$1" what="$2" image from name arch platform=() shot screen=() x="" run code
  name="${what##*=}"; image="${what%=*}"; arch="$(uname -m | sed 's/x86_64/amd64/; s/aarch64/arm64/')"
  case "$image" in
    linux/386:*) platform=(--platform linux/386); arch=386; image="${image#*:}" ;;
    linux/arm/v7:*) platform=(--platform linux/arm/v7); arch=armv7; image="${image#*:}" ;;
  esac
  shot="$(echo "$image-$arch" | tr '/:' '--')"
  # The same name for two processors, fetched at the same moment, gets one of them the other's copy.
  from="$image"
  case "$arch" in 386) from="i386/$image" ;; armv7) from="arm32v7/$image" ;; esac
  # Software drawing through an emulated processor is too slow to say anything.
  if [ "$arch" != armv7 ]; then
    # As root, like the app inside: another account may not share its memory, and newer systems then draw nothing.
    sudo Xvfb ":$n" -screen 0 1280x800x24 -ac >/dev/null 2>&1 & x=$!
    screen=(-e "DISPLAY=:$n" -v /tmp/.X11-unix:/tmp/.X11-unix)
  fi
  timeout 600 docker run --rm --ipc=host ${platform[@]+"${platform[@]}"} ${screen[@]+"${screen[@]}"} -e ARCH="$arch" -e NAME="$name" -e SHOT="$shot" \
    -e WITTYMEDIARENAMER_MUTE=1 -v "$PACKAGES:/p:ro" -v "$OUT:/out" "$from" sh -c "$inside" > "$OUT/$shot.log" 2>&1 & run=$!
  while kill -0 "$run" 2>/dev/null; do
    if [ -e "$OUT/$shot.ready" ] && [ ! -e "$OUT/$shot.png" ]; then import -display ":$n" -window root "$OUT/$shot.png"; fi
    sleep 1
  done
  wait "$run"; code=$?
  [ -z "$x" ] || sudo kill "$x"
  # A black picture is only a few hundred bytes.
  if [ "$code" = 0 ] && [ -n "$x" ] && [ "$(stat -c %s "$OUT/$shot.png")" -lt 20000 ]; then echo "The window stayed black" >> "$OUT/$shot.log"; code=1; fi
  [ "$code" = 0 ] && echo "ok      $image $arch" || { echo "FAILED  $image $arch"; tail -25 "$OUT/$shot.log"; }
  return "$code"
}

n=90; all=()
for w in "$@"; do n=$((n + 1)); try "$n" "$w" & all+=($!); done
bad=0
for p in "${all[@]}"; do wait "$p" || bad=1; done
exit "$bad"
