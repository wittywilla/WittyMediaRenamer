#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Copyright (C) 2026 WittyWilla and contributors
# Makes the Mac app and its installer (.pkg) from the portable folder. Runs on a Mac only.
#
#   packaging/macos/build-pkg.sh <version> <portable folder> <arm64|amd64> <out folder>
#
# APPLE_APP_IDENTITY, APPLE_INSTALLER_IDENTITY and APPLE_NOTARY_PROFILE sign and notarize it. Without them the app is
# signed ad hoc and the installer isn't signed, and macOS warns about it.
set -euo pipefail
cd "$(dirname "$0")/../.."
VERSION="${1:?version}"; FROM="${2:?portable folder}"; ARCH="${3:?arch}"; OUT="${4:?out folder}"
mkdir -p "$OUT"; OUT="$(cd "$OUT" && pwd)"
case "$ARCH" in arm64) CPU=arm64 ;; amd64) CPU=x86_64 ;; *) echo "unknown arch $ARCH" >&2; exit 2 ;; esac
# Numbers only: 2026.12.30.10 for 2026.12.30-testing.10.
NUMBER="$(printf '%s' "$VERSION" | sed -E 's/^([0-9]+\.[0-9]+\.[0-9]+)-(testing|nightly)\.([0-9]+)$/\1.\3/; s/^([0-9.]+).*/\1/')"

work="$(mktemp -d)"; trap 'rm -rf "$work"' EXIT
fill() { sed -e "s|@NUMBER@|$NUMBER|g" -e "s|@VERSION@|$VERSION|g" -e "s|@CPU@|$CPU|g" "$1" > "$2"; }
root="$work/root"; app="$root/Applications/WittyMediaRenamer.app/Contents"
mkdir -p "$app/MacOS" "$app/Resources" "$root/usr/local/bin" "$work/resources"
install -m 0755 "$FROM/wittymediarenamer" "$app/MacOS/wittymediarenamer"
fill packaging/macos/Info.plist "$app/Info.plist"
cp assets/icon/icon.icns "$app/Resources/icon.icns"
# An installed copy keeps its settings in the Library folder, not in Applications.
printf '{"product":"WittyMediaRenamer","kind":"pkg"}\n' > "$app/Resources/package-info.json"
cp -R "$FROM/README.md" "$FROM/LICENSE" "$FROM/THIRD-PARTY.md" "$FROM/docs" "$FROM/licenses" "$app/Resources/"
ln -s /Applications/WittyMediaRenamer.app/Contents/MacOS/wittymediarenamer "$root/usr/local/bin/wittymediarenamer"
if [ -n "${APPLE_APP_IDENTITY:-}" ]; then
  codesign --force --options runtime --timestamp --sign "$APPLE_APP_IDENTITY" "$root/Applications/WittyMediaRenamer.app"
else
  codesign --force --sign - "$root/Applications/WittyMediaRenamer.app"
fi
codesign --verify --strict "$root/Applications/WittyMediaRenamer.app"

# Always to Applications: otherwise the installer updates another copy it knows of, and says it worked.
pkgbuild --analyze --root "$root" "$work/parts.plist" >/dev/null
plutil -replace 0.BundleIsRelocatable -bool NO "$work/parts.plist"
plutil -replace 0.BundleIsVersionChecked -bool NO "$work/parts.plist"
pkgbuild --root "$root" --component-plist "$work/parts.plist" --identifier com.wittywilla.WittyMediaRenamer --version "$NUMBER" --install-location / "$work/app.pkg"
fill packaging/macos/distribution.xml "$work/distribution.xml"
cp assets/icon/icon-128.png "$work/resources/background.png"
target="$OUT/WittyMediaRenamer-$VERSION-macos-$ARCH.pkg"
productbuild --distribution "$work/distribution.xml" --package-path "$work" --resources "$work/resources" \
  ${APPLE_INSTALLER_IDENTITY:+--sign "$APPLE_INSTALLER_IDENTITY"} "$target"
if [ -n "${APPLE_NOTARY_PROFILE:-}" ]; then
  xcrun notarytool submit "$target" --keychain-profile "$APPLE_NOTARY_PROFILE" --wait
  xcrun stapler staple "$target"
fi
echo "   -> $target"
