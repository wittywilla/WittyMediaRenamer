#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-or-later
# Copyright (C) 2026 WittyWilla and contributors
"""Makes the packages of the Linux systems, each with that system's own names for what the app needs.

    python3 packaging/linux/packages.py <version> <portable folder> <amd64|arm64|armv7|386> <out folder>

Needs nfpm (scripts/nfpm.sh fetches it): NFPM= names the program. The program inside is the same in all of them.
"""

import json
import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent.parent

# What the window needs. The app looks for these when it starts, so no tool finds them by looking at the file.
DEB = "libx11-6 libx11-xcb1 libxcursor1 libxi6 libxrandr2 libxkbcommon0 libxkbcommon-x11-0 libwayland-client0 libwayland-egl1 libegl1 libgl1 libfontconfig1 xdg-utils"
FEDORA = "libX11 libX11-xcb libXcursor libXi libXrandr libxkbcommon libxkbcommon-x11 libwayland-client libwayland-egl libglvnd-egl libglvnd-glx fontconfig xdg-utils"
SUSE = "libX11-6 libX11-xcb1 libXcursor1 libXi6 libXrandr2 libxkbcommon0 libxkbcommon-x11-0 libwayland-client0 libwayland-egl1 Mesa-libEGL1 Mesa-libGL1 fontconfig xdg-utils"
ARCH = "libx11 libxcursor libxi libxrandr libxkbcommon libxkbcommon-x11 wayland libglvnd fontconfig xdg-utils"

# name: (kind of package, end of the file name, needs, comes along when it can, is mentioned, processors)
SYSTEMS = {
    "debian": ("deb", "deb", DEB, "ffmpeg vlc-plugin-base libvlc5 xdg-desktop-portal", "handbrake-cli", ("amd64", "arm64", "armv7", "386")),
    "ubuntu": ("deb", "deb", DEB, "ffmpeg vlc-plugin-base libvlc5 xdg-desktop-portal", "handbrake-cli", ("amd64", "arm64", "armv7")),
    "fedora": ("rpm", "rpm", FEDORA, "/usr/bin/ffmpeg vlc-libs xdg-desktop-portal", "HandBrake-cli", ("amd64", "arm64")),
    "opensuse": ("rpm", "rpm", SUSE, "/usr/bin/ffmpeg libvlc5 xdg-desktop-portal", "handbrake-cli", ("amd64", "arm64", "armv7", "386")),
    "arch": ("archlinux", "pkg.tar.zst", ARCH, "", "", ("amd64", "arm64")),
}
NAMES = {"debian": "Debian", "ubuntu": "Ubuntu", "fedora": "Fedora", "opensuse": "openSUSE", "arch": "Arch"}


def number(version, kind):
    """The version as apt, dnf and pacman put them in the right order, the same way as the server's packages."""
    m = re.fullmatch(r"(\d{4}\.\d+\.\d+)-(testing|nightly)\.(\d+)", version)
    if kind == "archlinux":
        return f"{m[1]}.{m[3]}" if m else version.replace("-", "")
    if m:
        return f"{m[1]}.{m[3]}" + ("~testing" if m[2] == "testing" else "+nightly")
    return version.replace("-", "~", 1)


def main():
    if len(sys.argv) != 5:
        sys.exit(__doc__)
    version, folder, arch, out = sys.argv[1], Path(sys.argv[2]).resolve(), sys.argv[3], Path(sys.argv[4]).resolve()
    out.mkdir(parents=True, exist_ok=True)
    for name, (kind, end, needs, recommends, suggests, archs) in SYSTEMS.items():
        if arch not in archs:
            continue
        with tempfile.TemporaryDirectory() as t:
            tree = Path(t) / "usr"
            subprocess.run([ROOT / "packaging/linux/tree.sh", version, folder, f"{kind}-{name}", tree], check=True)
            contents = [{"dst": "/usr/lib/wittymediarenamer", "type": "dir", "file_info": {"mode": 0o755}}]
            for f in sorted(tree.rglob("*")):
                to = "/usr/" + f.relative_to(tree).as_posix()
                if f.is_symlink():
                    contents.append({"src": os.readlink(f), "dst": to, "type": "symlink"})
                elif f.is_file():
                    contents.append({"src": str(f), "dst": to, "file_info": {"mode": 0o755 if os.access(f, os.X_OK) else 0o644}})
            about = {
                "name": "wittymediarenamer",
                "arch": {"armv7": "arm7"}.get(arch, arch),
                "platform": "linux",
                "version": number(version, kind),
                "version_schema": "none",
                "release": "1",
                "section": "video",
                "priority": "optional",
                "maintainer": "WittyWilla <noreply@users.noreply.github.com>",
                "homepage": "https://github.com/wittywilla/WittyMediaRenamer",
                "license": "AGPL-3.0-or-later",
                "description": "Give your media files proper names\n"
                f"Renames films, shows, music and games, with info and subtitles. Made for {NAMES[name]}.\n"
                "FFmpeg, HandBrake and VLC add converting and the preview when they are installed.",
                "contents": contents,
                "depends": needs.split(),
                "recommends": recommends.split(),
                "suggests": suggests.split(),
                "deb": {"compression": "xz"},
                "rpm": {"compression": "zstd", "group": "Applications/Multimedia"},
            }
            # JSON is YAML too.
            conf = Path(t) / "nfpm.yaml"
            conf.write_text(json.dumps(about), "utf-8")
            to = out / f"WittyMediaRenamer-{version}-linux-{arch}-{name}.{end}"
            subprocess.run([os.environ.get("NFPM", "nfpm"), "package", "--config", conf, "--packager", kind, "--target", to], check=True)
            print("   ->", to)


if __name__ == "__main__":
    main()
