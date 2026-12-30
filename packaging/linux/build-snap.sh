#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Copyright (C) 2026 WittyWilla and contributors
# Makes the snap from the portable folder. Needs Snapcraft, on a computer with the same processor. On a machine that is
# Ubuntu 24.04 and thrown away after, SNAPCRAFT_BUILD_ENVIRONMENT=host builds on the machine itself.
#
#   packaging/linux/build-snap.sh <version> <portable folder> <amd64|arm64> <out folder>
set -euo pipefail
cd "$(dirname "$0")/../.."
VERSION="${1:?version}"; FROM="${2:?portable folder}"; ARCH="${3:?arch}"; OUT="${4:?out folder}"
mkdir -p "$OUT"; OUT="$(cd "$OUT" && pwd)"
work="$(mktemp -d)"; trap 'rm -rf "$work"' EXIT
mkdir -p "$work/snap/gui"
packaging/linux/tree.sh "$VERSION" "$FROM" snap "$work/stage"
cp assets/icon/icon-256.png "$work/snap/gui/wittymediarenamer.png"
sed -i "s|^Icon=.*|Icon=\${SNAP}/share/icons/hicolor/256x256/apps/com.wittywilla.WittyMediaRenamer.png|" "$work/stage/share/applications/com.wittywilla.WittyMediaRenamer.desktop"
sed "s|\${VERSION}|$VERSION|" packaging/linux/snap/snapcraft.yaml > "$work/snap/snapcraft.yaml"
target="$OUT/WittyMediaRenamer-$VERSION-linux-$ARCH.snap"
(cd "$work" && snapcraft pack --build-for="$ARCH" --output "$work/out.snap")
mv "$work/out.snap" "$target"
echo "   -> $target"
