#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-or-later
# Copyright (C) 2026 WittyWilla and contributors
# Makes the FreeBSD package from the portable folder. Runs on FreeBSD: pkg create is its own tool.
#
#   packaging/freebsd/build-pkg.sh <version> <portable folder> <out folder>
#
# People install it with: pkg add WittyMediaRenamer-<version>-freebsd-amd64.pkg
set -eu
cd "$(dirname "$0")/../.."
VERSION="$1"; FROM="$2"; mkdir -p "$3"; OUT="$(cd "$3" && pwd)"
work="$(mktemp -d)"; trap 'rm -rf "$work"' EXIT
bash packaging/linux/tree.sh "$VERSION" "$FROM" freebsd-pkg "$work/root/usr/local"
# pkg reads 2026.12.30.10 as coming after 2026.12.30.9.
NUMBER="$(printf '%s' "$VERSION" | sed -E 's/^([0-9]+\.[0-9]+\.[0-9]+)-(testing|nightly)\.([0-9]+)$/\1.\3/; s/-/./g')"
# The window needs these. pkg fetches them when they are missing.
deps=""
for p in libX11 libXcursor libXi libXrandr libxkbcommon wayland libglvnd mesa-libs fontconfig xdg-utils; do
  deps="$deps  $(pkg rquery '%n: {origin: "%o", version: "%v"}' "$p" | head -1)
"
done
cat > "$work/+MANIFEST" <<EOF
name: wittymediarenamer
version: "$NUMBER"
origin: multimedia/wittymediarenamer
comment: "Give your media files proper names"
desc: "Renames films, shows, music and games so that media servers recognize them, with info and subtitles. FFmpeg, HandBrake and VLC add converting and the preview when they are installed."
maintainer: "noreply@users.noreply.github.com"
www: "https://github.com/wittywilla/WittyMediaRenamer"
prefix: /usr/local
abi: "FreeBSD:$(uname -r | cut -d. -f1):amd64"
licenselogic: single
licenses: [AGPLv3+]
deps: {
$deps}
EOF
( cd "$work/root" && find . \( -type f -o -type l \) | sed 's|^\./|/|' | sort ) > "$work/plist"
pkg create -M "$work/+MANIFEST" -r "$work/root" -p "$work/plist" -o "$work/out"
mv "$work"/out/*.pkg "$OUT/WittyMediaRenamer-$VERSION-freebsd-amd64.pkg"
echo "   -> $OUT/WittyMediaRenamer-$VERSION-freebsd-amd64.pkg"
