# Credits and licenses

WittyMediaRenamer is free software under the [AGPL-3.0-or-later](LICENSE). It stands on the work of many others. Thank you to all of them.

This page says who they are and what their licenses ask for. The full license texts are in the [licenses](licenses/) folder. It is written in plain words and is not legal advice.

## Programs that come in the portable folder

They are in `tools/`, unchanged. `tools/SOURCES.txt` has the exact version, how it was built, its checksum and where its source is. You may replace any of them with your own build.

A copy made without these tools has none of this section's programs in it.

### FFmpeg and ffprobe

- Reads, converts and joins video and sound. By the FFmpeg developers: <https://ffmpeg.org>
- FFmpeg itself is under the LGPL 2.1 or later. The builds meant for this app also have parts under the GPL (such as x264 and x265), so as a whole they are under the **GPL 3 or later**: [GPL-3.0.txt](licenses/GPL-3.0.txt), [LGPL-2.1.txt](licenses/LGPL-2.1.txt)
- Built for macOS by [Martin Riedl](https://ffmpeg.martin-riedl.de/), for Windows and Linux by [FFmpeg-Builds (BtbN)](https://github.com/FFmpeg-Builds/FFmpeg-Builds)
- Source: <https://ffmpeg.org/download.html>
- Runs as a separate program.
- No build with FFmpeg's "nonfree" parts is ever included. The packaging script refuses one.
- FFmpeg is a trademark of Fabrice Bellard, originator of the FFmpeg project. We don't own FFmpeg, and its makers have nothing to do with this app.

### HandBrake

- Converts video with ready-made settings. By the HandBrake team: <https://handbrake.fr>
- **GPL version 2 only**, for a finished build: [GPL-2.0.txt](licenses/GPL-2.0.txt)
- Source: <https://github.com/HandBrake/HandBrake>
- Runs as a separate program, `HandBrakeCLI`. It is never linked into this app. That matters, because GPL "version 2 only" code can't be combined into one program with AGPL code.

### VLC and libVLC

- Plays the small preview. By VideoLAN and the VLC authors: <https://www.videolan.org>
- libVLC and its core are under the **LGPL 2.1 or later**: [LGPL-2.1.txt](licenses/LGPL-2.1.txt). Several of VLC's plugins are under the **GPL 2 or later**, so the VLC folder as a whole is too: [GPL-2.0.txt](licenses/GPL-2.0.txt), [GPL-3.0.txt](licenses/GPL-3.0.txt)
- Source: <https://www.videolan.org/vlc/download-sources.html>
- Loaded in a small process of its own. The plugins that draw VLC's own windows are left out.
- VLC and VideoLAN are trademarks of VideoLAN. We are not part of VideoLAN.

### What is inside those programs

FFmpeg, HandBrake and VLC are themselves built from many libraries, among them x264, x265, SVT-AV1, dav1d, libaom, libvpx, LAME, Opus, Vorbis, libass, FreeType, HarfBuzz, OpenSSL, zlib and libbluray. Their names, versions and licenses are in the sources and build recipes that `tools/SOURCES.txt` links to.

## The font

**Inter**, copyright 2016 The Inter Project Authors, <https://github.com/rsms/inter>. SIL Open Font License 1.1: [Inter-OFL-1.1.txt](licenses/Inter-OFL-1.1.txt)

The interface library egui brings a few more fonts for symbols. Their licenses are in the list of crates.

## Libraries built into the program

The program is written in Rust and uses several hundred open source libraries ("crates"). [RUST-CRATES.txt](licenses/RUST-CRATES.txt) lists every one with its version, license, source link and full license text. Among the main ones:

| | |
| --- | --- |
| [egui and eframe](https://github.com/emilk/egui) | the window |
| [rusqlite](https://github.com/rusqlite/rusqlite), with [SQLite](https://sqlite.org) (public domain) | the rename history |
| [ureq](https://github.com/algesten/ureq) and [rustls](https://github.com/rustls/rustls) | talking to online services |
| [lofty](https://github.com/Serial-ATA/lofty-rs) | music tags |
| [image](https://github.com/image-rs/image) | pictures |
| [serde](https://serde.rs), [regex](https://github.com/rust-lang/regex), [jiff](https://github.com/BurntSushi/jiff), [clap](https://github.com/clap-rs/clap) | data, text, dates and the command line |

The list is made from `Cargo.lock`. After a library was added or changed, run:

```bash
python3 scripts/crates.py
```

`python3 scripts/crates.py --check` only says whether the list is up to date. The packaging script always makes a fresh one for the folder it builds.

## Where the information comes from

These services are asked only when you look something up. Their data belongs to them or to the people who added it, and isn't part of this app's license. **Some of it may not be used commercially**, even though the app itself may be.

| Service | Used for | Credit and terms |
| --- | --- | --- |
| [TMDB](https://www.themoviedb.org) | movies, shows, pictures | This application uses TMDB and the TMDB APIs but is not endorsed, certified, or otherwise approved by TMDB. Non-commercial use. [Terms](https://www.themoviedb.org/api-terms-of-use) |
| [TheTVDB](https://www.thetvdb.com) | shows and episode orders | Metadata provided by TheTVDB. Please consider adding missing information or subscribing. [Terms](https://thetvdb.com/tos) |
| [TVmaze](https://www.tvmaze.com) | shows and episode orders | Data from TVmaze, [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/). [Terms](https://www.tvmaze.com/api) |
| [Wikidata](https://www.wikidata.org) | movies | Data from Wikidata, [CC0](https://creativecommons.org/publicdomain/zero/1.0/) |
| [Wikipedia](https://en.wikipedia.org) | descriptions of movies | Text by Wikipedia's authors, [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/). Shortened to the summary |
| [AniList](https://anilist.co) | names of anime | Data from AniList. Free for non-commercial use. [Terms](https://docs.anilist.co/guide/terms-of-use) |
| [MusicBrainz](https://musicbrainz.org) | music | Data from MusicBrainz. The main data is [CC0](https://creativecommons.org/publicdomain/zero/1.0/). Genres and tags are [CC BY-NC-SA 3.0](https://creativecommons.org/licenses/by-nc-sa/3.0/): non-commercial. [Terms](https://musicbrainz.org/doc/About/Data_License) |
| [Cover Art Archive](https://coverartarchive.org) | album covers | Covers belong to their owners |
| [YouTube](https://www.youtube.com) | title and channel of a download | Asked through YouTube's public oEmbed address |
| [OpenSubtitles.com](https://opensubtitles.com) | subtitles | Subtitles provided by [OpenSubtitles.com](https://opensubtitles.com). [Terms](https://opensubtitles.stoplight.io/docs/opensubtitles-api/f43c0749230b3-terms-of-use-for-integrators) |
| [Subvault](https://www.subvault.tv) | subtitles of shows | Subtitles from Subvault (formerly Gestdown), which gathers them from Addic7ed and others |
| [SubDL](https://subdl.com) | subtitles | Subtitles provided by SubDL |
| [SubSource](https://subsource.net) | subtitles | Subtitles provided by SubSource |
| [ChaptersDB](https://chaptersdb.com) | chapters | Chapter lists sent in by users of [ChaptersDB](https://chaptersdb.com). Free to ask, without a key. It names no license for the lists |
| [ChapterDB](https://chapterdb.net) | chapters | Chapter data from [ChapterDB](https://chapterdb.net). [Terms](https://chapterdb.net/legal/api-terms) |
| [TheIntroDB](https://theintrodb.org) | parts to skip | Data from [TheIntroDB](https://theintrodb.org). Non-commercial use. [Terms](https://theintrodb.org/docs/terms) |
| [IntroDB](https://introdb.app) | parts to skip | Contains data from IntroDB (introdb.app), available under the ODbL. [ODbL 1.0](https://opendatacommons.org/licenses/odbl/1-0/) |
| [AniSkip](https://api.aniskip.com) | parts to skip in anime | Skip times from AniSkip (https://aniskip.com), available under the ODbL 1.0. [ODbL 1.0](https://opendatacommons.org/licenses/odbl/1-0/) |
| [SponsorBlock](https://sponsor.ajay.app) | parts to skip in YouTube downloads | Uses SponsorBlock data from https://sponsor.ajay.app/, licensed under [CC BY-NC-SA 4.0](https://creativecommons.org/licenses/by-nc-sa/4.0/): non-commercial |
| [TheDiscDb](https://thediscdb.com) | chapter names from discs | Data from TheDiscDb. Copyright 2021 Luke Foust, [MIT](https://github.com/TheDiscDb/data/blob/main/LICENSE) |
| [libretro-database](https://github.com/libretro/libretro-database) | names of games | Game data from libretro-database, [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/), with data from [No-Intro](https://no-intro.org) and [Redump](http://redump.org) |

### Logos

> **Logos are not free to use just because they can be downloaded.** They belong to the companies they stand for. Most are trademarks and many are under copyright, even where Wikimedia Commons calls one "public domain". They are meant for your own library. Before you publish, share or sell anything with a logo in it, read its page on Wikimedia Commons, and ask its owner if you are unsure. This app and the Wikimedia Foundation give you no right to use them.

Logos of titles, networks, studios and labels come from [Wikimedia Commons](https://commons.wikimedia.org), found through Wikidata. In a witty file each one is kept with the address of its page, and with the license and trademark mark given there. No logo comes with this app.

The names and logos of all services belong to their owners. None of them made, checked or endorses this app.

## For anyone who passes the app on

If you only use the app, nothing here asks anything of you. If you give copies to others, with FFmpeg, HandBrake or VLC inside, their licenses ask for this:

1. **Keep the license texts**, this page and `tools/SOURCES.txt` with every copy.
2. **Offer the matching source.** That is the source of exactly the version you pass on, with the libraries inside it, the build scripts and the build settings. A link to a project's front page isn't enough.
3. **Put it beside the download.** The GPL 3 (FFmpeg) lets the source be on another server if you clearly say where. The GPL 2 (HandBrake) speaks of getting it "from the same place". So the safe way is one source archive next to the app's download, for as long as the app can be downloaded there.
4. **Add no limits.** Everyone may use, change and pass on these programs under the same licenses.
5. **Never pass on a build with FFmpeg's nonfree parts.** See the [README](README.md#ffmpegs-nonfree-parts).
6. **Offer the app's own source too.** It is under the AGPL. If you changed it, that means your version.

How the source archive is put together is in `docs/packaging.md` in the source code.
