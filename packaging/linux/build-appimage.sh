#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Copyright (C) 2026 WittyWilla and contributors
# Makes the AppImage from the portable folder: one file that runs on most Linux desktops, with nothing installed.
#
#   packaging/linux/build-appimage.sh <version> <portable folder> <amd64|arm64> <out folder>
#
# appimagetool and the runtime are downloaded into .tools: exactly the files tools.lock names.
set -euo pipefail
cd "$(dirname "$0")/../.."
VERSION="${1:?version}"; FROM="${2:?portable folder}"; ARCH="${3:?arch}"; OUT="${4:?out folder}"
ID=com.wittywilla.WittyMediaRenamer
case "$ARCH" in
  amd64) IMAGE_ARCH=x86_64 ;;
  arm64) IMAGE_ARCH=aarch64 ;;
  *) echo "there is no AppImage for $ARCH" >&2; exit 2 ;;
esac
mkdir -p "$OUT" .tools

get() {
  local want url
  read -r want url < <(awk -v n="$1" '$1 == n { print $2, $3 }' packaging/linux/tools.lock)
  [ -s ".tools/$1" ] || curl -fsSL --retry 3 -A MediaRenamer-build -o ".tools/$1" "$url"
  echo "$want  .tools/$1" | sha256sum -c - || { rm -f ".tools/$1"; return 1; }
}
tool="appimagetool-$(uname -m)"
get "$tool"; chmod +x ".tools/$tool"
get "runtime-$IMAGE_ARCH"

work="$(mktemp -d)"; trap 'rm -rf "$work"' EXIT
app="$work/WittyMediaRenamer.AppDir"
mkdir -p "$app"
packaging/linux/tree.sh "$VERSION" "$FROM" appimage "$app/usr"
cp "$app/usr/share/applications/$ID.desktop" "$app/"
cp assets/icon/icon-256.png "$app/$ID.png"
ln -s "$ID.png" "$app/.DirIcon"
ln -s usr/lib/wittymediarenamer/wittymediarenamer "$app/AppRun"
target="$OUT/WittyMediaRenamer-$VERSION-linux-$ARCH.AppImage"
rm -f "$target"
# Unpacking itself to run means this computer needs no FUSE.
ARCH="$IMAGE_ARCH" VERSION="$VERSION" APPIMAGE_EXTRACT_AND_RUN=1 \
  ".tools/$tool" --no-appstream --runtime-file ".tools/runtime-$IMAGE_ARCH" "$app" "$target"
chmod +x "$target"
echo "   -> $target"
