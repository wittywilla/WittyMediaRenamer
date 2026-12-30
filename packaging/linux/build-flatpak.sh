#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Copyright (C) 2026 WittyWilla and contributors
# Makes the Flatpak bundle from the portable folder. Needs flatpak and flatpak-builder, on a computer with the same
# processor. The runtime comes from Flathub the first time.
#
#   packaging/linux/build-flatpak.sh <version> <portable folder> <amd64|arm64> <out folder>
set -euo pipefail
cd "$(dirname "$0")/../.."
VERSION="${1:?version}"; FROM="${2:?portable folder}"; ARCH="${3:?arch}"; OUT="${4:?out folder}"
ID=com.wittywilla.WittyMediaRenamer
FLATHUB=https://dl.flathub.org/repo/flathub.flatpakrepo
case "$ARCH" in
  amd64) FLATPAK_ARCH=x86_64 ;;
  arm64) FLATPAK_ARCH=aarch64 ;;
  *) echo "there is no Flatpak for $ARCH" >&2; exit 2 ;;
esac
mkdir -p "$OUT"
work="$(mktemp -d)"
# flatpak-builder leaves folders nobody may write in.
trap 'chmod -R u+w "$work" 2>/dev/null; rm -rf "$work"' EXIT
packaging/linux/tree.sh "$VERSION" "$FROM" flatpak "$work/stage"
cp "packaging/linux/flatpak/$ID.yaml" "$work/"
flatpak remote-add --user --if-not-exists flathub "$FLATHUB"
flatpak-builder --user --arch="$FLATPAK_ARCH" --install-deps-from=flathub --force-clean --disable-rofiles-fuse \
  --default-branch=stable --state-dir="$work/state" --repo="$work/repo" "$work/build" "$work/$ID.yaml"
target="$OUT/WittyMediaRenamer-$VERSION-linux-$ARCH.flatpak"
rm -f "$target"
flatpak build-bundle --arch="$FLATPAK_ARCH" --runtime-repo="$FLATHUB" "$work/repo" "$target" "$ID" stable
echo "   -> $target"
