# Making the downloads

Every download starts as the portable folder. [The installers](#the-installers) are made from it.

## The portable folder

`scripts/package.py` builds the program and puts it into one folder that runs from anywhere, with an archive of it. It downloads nothing. It needs Python 3.9 or newer and Rust.

```bash
python3 scripts/package.py --tools ~/wmr-tools/macos-arm64
```

To try it without the tools:

```bash
python3 scripts/package.py --without ffmpeg --without handbrake --without vlc
```

The result is in `target/portable/`, or in the folder given with `--out`. `--help` lists the rest. Run it on the system it is for: only there can it start each program to see that it works.

## What comes out

```text
WittyMediaRenamer-0.1.0-macos-arm64/
├── wittymediarenamer          (wittymediarenamer.exe on Windows)
├── README.md, LICENSE, THIRD-PARTY.md
├── licenses/                  the texts, and RUST-CRATES.txt made fresh
└── tools/
    ├── ffmpeg, ffprobe
    ├── HandBrakeCLI
    ├── vlc/                   libVLC and its plugins, for the preview
    └── SOURCES.txt            version, license, build, source and checksum of each
```

A ZIP for macOS and Windows, a `.tar.gz` for Linux, and a `.sha256` beside it. `WittyMediaRenamer-data`, where the app keeps settings and keys, is never in it: unpacking a new version over an old one keeps them.

## The folder with the tools

One folder for each system, filled by hand from the builds below:

| | macOS | Windows | Linux |
| --- | --- | --- | --- |
| FFmpeg | `ffmpeg`, `ffprobe` | `ffmpeg.exe`, `ffprobe.exe` | `ffmpeg`, `ffprobe` |
| HandBrake | `HandBrakeCLI` | `HandBrakeCLI.exe` | `HandBrakeCLI` |
| VLC | `VLC.app`, as it is in the `.dmg` | `vlc/`, the folder in the ZIP, renamed | `vlc/lib/` and `vlc/plugins/` |

What the script checks, and stops at:

- FFmpeg was built with `--enable-nonfree`, or it can't be read how it was built. This is read from the file itself, so it works for another system's build too.
- Fraunhofer's AAC encoder is in FFmpeg or HandBrake.
- A file is for another system or processor.
- On macOS, a program needs libraries that other Macs don't have. On Linux it only says so.
- A tool's version isn't the one in `scripts/tools.json`, for then the source link would be wrong. When a program can't be started here, this is only a note.
- The name of this computer's home folder is in any file.

## Which builds

Looked up on 29 December 2026. **None of them has been downloaded yet.** Direct links and checksums are in [`scripts/tools.json`](../scripts/tools.json).

| For | Build | Download | License |
| --- | --- | --- | --- |
| macOS, Apple chip | [FFmpeg 9.1 by Martin Riedl](https://ffmpeg.martin-riedl.de/) (two files) | 57.2 MB | GPL 3 or later |
| macOS, Intel | the same | 68.0 MB | GPL 3 or later |
| macOS, both | [HandBrakeCLI 1.12.0](https://github.com/HandBrake/HandBrake/releases/tag/1.12.0) | 39.8 MB | GPL 2 only |
| macOS, Apple chip | [VLC 3.0.24](https://get.videolan.org/vlc/3.0.24/) | 57.0 MB | LGPL 2.1 or later, with GPL 2 or later plugins |
| macOS, Intel | the same | 63.5 MB | the same |
| Windows x64 | [FFmpeg 9.1, FFmpeg-Builds (BtbN)](https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/tag/autobuild-2026-11-30-12-45) | 205.0 MB | GPL 3 or later |
| Windows ARM | the same | 145.3 MB | GPL 3 or later |
| Windows x64 | HandBrakeCLI 1.12.0 | 27.3 MB | GPL 2 only |
| Windows ARM | HandBrakeCLI 1.12.0 | 20.4 MB | GPL 2 only |
| Windows x64 | VLC 3.0.24 | 82.8 MB | as above |
| Windows ARM | VLC 3.0.24 | 76.7 MB | as above |
| Linux x64 | FFmpeg 9.1, FFmpeg-Builds (BtbN) | 64.5 MB | GPL 3 or later |
| Linux ARM | the same | 54.5 MB | GPL 3 or later |

In all: 154.0 MB for a Mac with an Apple chip, 171.3 MB for an Intel Mac, 315.0 MB and 242.4 MB for Windows x64 and ARM, 64.5 MB and 54.5 MB for Linux x64 and ARM.

FFmpeg-Builds keeps the last build of each month for two years, and daily ones for two weeks. So the one above is from the end of a month.

### Linux has a gap

There is no official HandBrakeCLI for Linux outside its Flatpak, and no official portable VLC. For now leave them out:

```bash
python3 scripts/package.py --tools ~/wmr-tools/linux-x64 --without handbrake --without vlc
```

The app then uses those that are installed. On Debian and Ubuntu the packages are `handbrake-cli`, `libvlc5` and `vlc-plugin-base`. To include them, both would have to be built from source on an old system, and added to `scripts/tools.json`.

## The source archive

Whoever publishes a folder with tools in it has to offer the matching source beside it: [THIRD-PARTY.md](../THIRD-PARTY.md#for-anyone-who-passes-the-app-on) says why. For each download page:

1. The source of each tool, from the `source` links in `scripts/tools.json`.
2. The libraries built into them. HandBrake's and VLC's `contrib` folders and FFmpeg-Builds' `scripts.d` say which, in which version and from where. HandBrake's own source archive most likely doesn't hold them.
3. The build recipes, from the `recipe` links.
4. The app's own source at the same version.

The script doesn't do this yet. It has to be done before the first folder with tools is published.

## The installers

`.github/workflows/release.yml` makes all of them when a `build-…` tag is pushed. Started by hand it makes and tries them, and publishes nothing. Each script takes the version, the portable folder made with `--build <version>`, the processor and the folder for the result:

| Download | Script | Runs on |
| --- | --- | --- |
| Mac `.pkg` | `packaging/macos/build-pkg.sh` | macOS |
| Windows `.msi` | `packaging/windows/build-msi.ps1` | Windows, with the WiX Toolset |
| Debian, Ubuntu, Fedora, openSUSE, Arch | `packaging/linux/packages.py` | any, with nfpm |
| AppImage | `packaging/linux/build-appimage.sh` | Linux |
| Flatpak | `packaging/linux/build-flatpak.sh` | Linux |
| Snap | `packaging/linux/build-snap.sh` | Ubuntu 24.04 |
| FreeBSD `.pkg` | `packaging/freebsd/build-pkg.sh` | FreeBSD |

- **Another Linux system** is one line in `packages.py`, with its names for what the window needs, and one image in the workflow's test.
- **Installed copies** have `package-info.json` beside the program. With it, settings go to the account's app data and not beside the program.
- **Windows has the program twice**: `wittymediarenamer.exe` opens the window without a black one beside it, and `wittymediarenamer.com` is the same for terminals.
- **FreeBSD on ARM is missing**: Rust has no standard library for it.
- **The icon** is drawn by `scripts/icon.py` into `assets/icon`.

`packaging/linux/try.sh` and `packaging/windows/try.ps1` install each on a fresh system, open the window, take a picture and remove it.

## Signing

Nothing is signed or notarized yet. `build-pkg.sh` does it when Apple's certificates are set. macOS and Windows will warn when the program is first opened. The [README](../README.md#the-first-start) says what to do.
