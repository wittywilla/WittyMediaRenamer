#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Copyright (C) 2026 WittyWilla and contributors
# Lays the app out as Linux expects it, from the portable folder scripts/package.py made.
#
#   packaging/linux/tree.sh <version> <portable folder> <kind> <where to>
#
# <where to> gets bin, lib, share, as they go under /usr. <kind> says which installer owns the copy.
set -euo pipefail
cd "$(dirname "$0")/../.."
VERSION="${1:?version}"; FROM="${2:?portable folder}"; KIND="${3:?kind}"; TO="${4:?where to}"
ID=com.wittywilla.WittyMediaRenamer
[ -x "$FROM/wittymediarenamer" ] || { echo "$FROM has no wittymediarenamer" >&2; exit 1; }
# FreeBSD's install makes no folders.
put() { mkdir -p "$(dirname "$2")"; install -m 0644 "$1" "$2"; }
lib="$TO/lib/wittymediarenamer"; doc="$TO/share/doc/wittymediarenamer"
mkdir -p "$TO/bin" "$lib" "$doc"
install -m 0755 "$FROM/wittymediarenamer" "$lib/wittymediarenamer"
# Installed copies keep settings in the account's own data folder, not beside the program.
printf '{"product":"WittyMediaRenamer","kind":"%s"}\n' "$KIND" > "$lib/package-info.json"
ln -s ../lib/wittymediarenamer/wittymediarenamer "$TO/bin/wittymediarenamer"
cp -R "$FROM/README.md" "$FROM/LICENSE" "$FROM/THIRD-PARTY.md" "$FROM/docs" "$FROM/licenses" "$doc/"
put "packaging/linux/$ID.desktop" "$TO/share/applications/$ID.desktop"
mkdir -p "$TO/share/metainfo"
sed -e "s|@VERSION@|$VERSION|" -e "s|@DATE@|$(date -u +%F)|" "packaging/linux/$ID.metainfo.xml" > "$TO/share/metainfo/$ID.metainfo.xml"
for n in 16 24 32 48 64 128 256 512; do
  put "assets/icon/icon-$n.png" "$TO/share/icons/hicolor/${n}x$n/apps/$ID.png"
done
put assets/icon/icon.svg "$TO/share/icons/hicolor/scalable/apps/$ID.svg"
