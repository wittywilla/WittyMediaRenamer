<img src="assets/icon/icon-128.png" alt="" width="96" height="96">

# WittyMediaRenamer

Gives your media files proper names. It works out what each file is, looks up the details, and renames it so that WittyMediaServer, Plex, Jellyfin, Emby or Kodi recognizes it. It runs on macOS, Windows, Linux and FreeBSD, installed or from one folder.

**This is an early version, 0.1.** The command line and the window work. Both are still being tested. See [What isn't finished](#what-isnt-finished).

New here? [Your first folder](docs/getting-started.md) goes from the download to the first renamed folder. [Everything the app can do](docs/features.md) lists each feature and where it is.

## What it does

- **Renames** movies, TV shows, anime, music, music videos, audiobooks, games (ROMs), disc images, YouTube downloads and books or comics. You see the new names first, and nothing changes until you say so.
- **Finds the titles by itself.** The search begins as soon as files are added. It sends what was read from the name, mostly titles and years, and never the files. You can turn it off, and then it waits until you ask.
- **Does it all with one button.** It renames, then finds subtitles and, if you want, chapters. Only what surely fits is saved. The rest waits for you. At the end it says what was done, with an Undo for all of it.
- **Puts things back.** Each rename is kept in a history and can be undone. A record that came with someone else's folder only gives the files their old names, and never moves them out of that folder.
- **Knows several episode orders.** A show can be numbered as first aired, by disc, by one count across all seasons, or by a region's order where a source has one. Files can be changed from one order to another.
- **Saves info, pictures and subtitles** in the form your player reads: all in one `.wittyinfo` for WittyMediaServer, separate files for Plex, Jellyfin, Emby and Kodi, or both. **Each of the three can be left out**, for any player. Music gets a `.wittyaudio` and games a `.wittyplay`.
- **Finds subtitles** on OpenSubtitles and Subvault, and with your own free key on SubDL and SubSource. You can read one, or watch the video with it, before it is saved.
- **Finds chapters** and parts to skip, such as intros. It asks chaptersdb.com and others without a key, and chapterdb.net if you give it a key. They are saved in a `.wittyinfo` or in the video itself.
- **Tidies a library you have already**, on the page Tidy up: pack loose files into `.wittyinfo`, unpack them, or keep both up to date. Scan for changes, say what specials and extras are and sort them into folders, and see which episodes are missing.
- **Converts** video and sound with FFmpeg or HandBrake, from ready choices. It says beforehand about how much smaller a file will be, and at worst. Each new file is checked. One that is far too small, too short or broken is set aside for you to look at. Your original always stays.
- **Converts by itself**, if you turn it on: it watches folders, says for each file what it would do and why, and works through a queue. Originals stay unless you allow replacing them, and even then they are kept for some days. See [Automatic conversion](docs/automatic-conversion.md).
- **Takes seek previews along**: the `.trickplay` and `.wittyseek` folder of a video is renamed with it.
- **Knows networks, studios and labels**, and keeps their names and logos in the witty files. The logos come from Wikimedia Commons, or from TMDB with a key. **They belong to their owners: most are trademarks, and many are under copyright.** Each one is saved with its source and what is said there of its rights. Read [the notice](THIRD-PARTY.md#logos) before you pass a file with logos on.
- **Recognizes games** by their checksum, with the game lists of the libretro project.

## The window

- **At the first start** it asks one question, "Where do you watch?", and sets the names and the form of the rest by your answer. More choices are there for those who want them.
- **A start page** shows what each part does, and how to add files. "Tell me more" explains the app with drawings.
- **One dense list** with the current name, the new name and what still needs an answer. Questions stand in the list, right under the file they are about. Rows are compact, or comfortable with posters.
- **Three layouts and five sets of colors**, dark and light. The details of a file open at the right, under the file, or beside a list of the titles. Change it in Preferences, General. The size of the text is there too.
- **Tutorials** for each page are short and can be turned off. The "?" at the top starts one.

## Installing it

Everything is on the [releases page](https://github.com/wittywilla/WittyMediaRenamer/releases). Take the file that ends in:

| Your computer | File | How |
| --- | --- | --- |
| Mac, Apple chip | `macos-arm64.pkg` | Open it |
| Mac, Intel chip | `macos-amd64.pkg` | Open it |
| Windows | `windows-amd64.msi`, on ARM `windows-arm64.msi` | Open it |
| Debian | `linux-amd64-debian.deb` | `sudo apt install ./` and the file's name |
| Ubuntu, Linux Mint, Pop!_OS | `linux-amd64-ubuntu.deb` | `sudo apt install ./` and the file's name |
| Fedora | `linux-amd64-fedora.rpm` | `sudo dnf install ./` and the file's name |
| openSUSE | `linux-amd64-opensuse.rpm` | `sudo zypper install --allow-unsigned-rpm ./` and the file's name |
| Arch, Manjaro, EndeavourOS | `linux-amd64-arch.pkg.tar.zst` | `sudo pacman -U` and the file's name |
| Any Linux | `linux-amd64.AppImage` | Allow it to run, then open it |
| Any Linux with Flatpak | `linux-amd64.flatpak` | `flatpak install` and the file's name |
| Any Linux with Snap | `linux-amd64.snap` | `sudo snap install --dangerous --classic` and the file's name |
| FreeBSD 14 | `freebsd-amd64.pkg` | `pkg add` and the file's name |

On an ARM processor take `arm64` instead of `amd64`, or `armv7` for a 32-bit one. `386` is for old 32-bit PCs. The AppImage, Flatpak, Snap, Fedora and Arch files are for 64-bit processors only.

An installed copy keeps settings, keys and history in your account's own folder for app data. Updating and removing the app leave them there. Preferences, Logs shows the folder. The Flatpak brings its own surroundings: FFmpeg is in them, but it can't use the VLC and HandBrake on your computer.

The app's icon is in [assets/icon](assets/icon), in every size and form.

## The portable folder

The `.zip` and `.tar.gz` files need no installing.

Everything is in one folder. Put it anywhere, on a USB stick too.

- The programs it needs are in `tools`: FFmpeg, HandBrake and VLC. A copy without them uses those installed on the computer.
- Settings, keys, history and logs are in `WittyMediaRenamer-data`, beside the program. To move to another computer, take the whole folder along. If the place can't be written to, they go to the system's usual folder for app data.
- **Your keys are in that folder as plain text.** Don't give your own copy to someone else. Give them a fresh one.
- To update, unpack the new version over the old one. Your settings stay.

The downloads come without FFmpeg, HandBrake and VLC for now, and use the ones installed on the computer. You can also [build it yourself](#building-it-yourself).

### The first start

The program isn't signed yet, so your system will warn you about a downloaded copy. Only go on if you got it from a place you trust.

- **macOS**: open it once, then go to System Settings, Privacy & Security, and choose "Open Anyway". This is the same for the installer. The programs in `tools` may be stopped in the same way, one after the other. This removes the mark from the whole folder at once. Change the path to yours:

  ```bash
  xattr -dr com.apple.quarantine ~/Downloads/WittyMediaRenamer-0.1.0-macos-arm64
  ```

- **Windows**: in the blue window choose "More info", then "Run anyway". This is the same for the installer.

## Using the command line

The program is called `wittymediarenamer`. This only shows the new names:

```bash
./wittymediarenamer rename ~/Movies
```

This renames:

```bash
./wittymediarenamer rename ~/Movies --go
```

This puts the last batch back:

```bash
./wittymediarenamer undo
```

| Command | What it does |
| --- | --- |
| `rename` | Shows new names, and renames with `--go`. `--offline` asks no service. `--style`, `--metadata`, `--action` and `--output` choose how and where |
| `orders` | Lists the episode orders of a show. `rename` takes them as `--from-order` and `--to-order` |
| `subs` | Finds subtitles, and saves the best one with `--get` |
| `chapters` | Finds chapters and parts to skip. `--save` keeps them in a `.wittyinfo`, `--embed` in the video |
| `convert` | Lists the ready choices, or converts with one of them by `--preset` |
| `auto` | Automatic conversion: flows, watched folders and the queue. Alone, it lists its own commands |
| `history`, `undo`, `import` | The history of renames |

`./wittymediarenamer help rename` explains one of them in full.

## Keys for online services

Much works without a key: TV shows from TVmaze, movies from Wikidata, music from MusicBrainz, and chapters from ChaptersDB. A key is like a password that a service gives you so that it knows who is asking. These services want one of your own:

| Service | What you get | Where to get a key |
| --- | --- | --- |
| TMDB | Movies and shows, with better pictures and descriptions | Make a free account, then [Settings, API](https://www.themoviedb.org/settings/api). For non-commercial use |
| TheTVDB | Shows, with many episode orders | [Sign up for a key](https://www.thetvdb.com/api-information/signup). A key of the kind paid for by its users also needs a PIN, which comes with a [subscription](https://thetvdb.com/subscribe) |
| ChapterDB (chapterdb.net) | More named chapters. ChaptersDB (chaptersdb.com) is another service, and is asked without a key | Make a [free account](https://chapterdb.net/register), then make a key in its settings |
| SubDL | Subtitles | Make a free account at [subdl.com](https://subdl.com), then a key in your account there |
| SubSource | Subtitles | Make a free account at [subsource.net](https://subsource.net), then a key in your account there |
| OpenSubtitles.com | Subtitles | See below. Not needed |

In the window, put them in under Preferences, Accounts. Without the window, they go into `WittyMediaRenamer-data/settings.json`, as `tmdb_key`, `tvdb_key`, `tvdb_pin`, `chapterdb_key`, `subdl_key`, `subsource_key` and `opensubtitles_key`. The first run of any command makes the folder. The file may not be there yet; then make one like this:

```json
{ "tmdb_key": "your key", "tvdb_key": "", "chapterdb_key": "" }
```

`TMDB_API_KEY`, `TVDB_API_KEY`, `SUBDL_API_KEY`, `SUBSOURCE_API_KEY` and `OPENSUBTITLES_API_KEY` in the environment work too.

**OpenSubtitles** is changing. Without a key, the app asks an older address of theirs that they have said they will shut down. Their newer service wants one key for the whole app, with each person signing in to their own account, and doesn't allow apps that send people to make a key themselves. So please don't make one for this app. This has to be arranged with them first.

Each service has its own terms. They are linked in [THIRD-PARTY.md](THIRD-PARTY.md#where-the-information-comes-from).

## FFmpeg's nonfree parts

FFmpeg can be built with a few parts whose licenses don't go together with the rest. The best known is Fraunhofer's AAC encoder (`libfdk_aac`). FFmpeg calls such a build "nonfree and unredistributable": you may build and use it yourself, but **nobody may pass it on**. So it can't come with this app, and we can't give you a link to one either.

You lose little. The FFmpeg meant for this app has its own AAC encoder and all the usual formats.

If you have built such an FFmpeg yourself, the app can use it. Put its path into `settings.json` as `ffmpeg` (and `ffprobe`). When it has Fraunhofer's encoder, one more choice shows up under `convert`. Then don't pass that folder on.

## Building it yourself

You need [Rust](https://rustup.rs) and a C compiler: Xcode's command line tools on macOS, the Visual Studio Build Tools on Windows, `gcc` on Linux. Rust fetches the right version of itself from `rust-toolchain.toml`.

```bash
cargo build --release
```

The program is then `target/release/wittymediarenamer`. The tests:

```bash
cargo test --workspace
```

For a whole portable folder, with Python 3.9 or newer, see [docs/packaging.md](docs/packaging.md) in the source code.

What is wanted but not built yet is in [docs/future-plans.md](docs/future-plans.md).

## What isn't finished

- **The window** was just redesigned, with two layouts to choose from, and still changes. A few small things of the old one have no place yet: see [Not found](docs/features.md#not-found).
- **Files on a network** (SMB, NFS, SFTP, FTP, WebDAV) have been tested against servers on the same computer, not yet against real network drives.
- **HandBrake** conversions have been tried on a Mac with short clips only.
- **Automatic conversion** is new. Try it on copies first. It hasn't been tried on Windows, or with servers other than FTP.
- **Seek previews** haven't been tried on Windows, or on servers other than FTP.
- **The tools in the download, installers and signing.** On Linux, HandBrake and VLC will have to be installed separately.
- **Subtitles** of movies may need a SubDL or SubSource key once OpenSubtitles closes its older address. Shows also have Subvault, which needs none. SubDL and SubSource are written after their documentation and haven't been tried with a real key.
- **Windows and Linux** haven't been tried by hand yet. The program is only built for them.

## License

WittyMediaRenamer is free software under the [GNU Affero General Public License](LICENSE), version 3 or later (AGPL-3.0-or-later). You may use it, change it and pass it on. If you pass it on, or let others use a changed version over a network, they have to be able to get its source too.

The programs, libraries, font and services it uses are credited in [THIRD-PARTY.md](THIRD-PARTY.md), with their license texts in [licenses](licenses/).
