//! Naming patterns.
//!
//! `{title}` is a value. `{season:02}` pads it. `{title|dots}` changes it. `<...>` is left out as a whole when any value
//! in it is empty: those two signs can't be in a file name anyway. `/` makes a folder.

use serde::{Deserialize, Serialize};

use crate::model::{Info, Kind};
use crate::chars::{Chars, ODD};
use crate::text::safe_part;

/// Which program the names are for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Style {
    #[default]
    Witty,
    /// Plain names that Plex, Jellyfin, Emby and Kodi all read: the same as for WittyMediaServer.
    Servers,
    Plex,
    Jellyfin,
    Kodi,
    /// No folders: only the file is renamed.
    InPlace,
    Custom,
}

impl Style {
    pub const ALL: [Style; 7] =
        [Style::Witty, Style::Servers, Style::Plex, Style::Jellyfin, Style::Kodi, Style::InPlace, Style::Custom];

    /// Those that are ready-made.
    pub const READY: [Style; 6] =
        [Style::Witty, Style::Servers, Style::Plex, Style::Jellyfin, Style::Kodi, Style::InPlace];

    pub fn label(self) -> &'static str {
        match self {
            Style::Witty => "WittyMediaServer",
            Style::Servers => "Plex, Jellyfin, Emby and Kodi",
            Style::Plex => "Plex with IDs",
            Style::Jellyfin => "Jellyfin / Emby with IDs",
            Style::Kodi => "Kodi",
            Style::InPlace => "File name only, no folders",
            Style::Custom => "My own patterns",
        }
    }

    pub fn pattern(self, kind: Kind) -> &'static str {
        let ep = "{title}< ({year})>/Season {season:02}/{title}< ({year})> - {sxe}< - {episode_title}>";
        let full = match (self, kind) {
            (Style::Plex, Kind::Movie) => {
                "{title}< ({year})>< {{imdb-{imdb}}}>/{title}< ({year})>< {{edition-{edition}}}>< - {resolution}>< - pt{part}>"
            }
            (Style::Plex, Kind::Episode | Kind::Anime) => ep,
            (Style::Jellyfin, Kind::Movie) => {
                "{title}< ({year})>< [imdbid-{imdb}]>/{title}< ({year})>< [imdbid-{imdb}]>< - {edition}>< - {resolution}>< - part{part}>"
            }
            (Style::Jellyfin, Kind::Episode | Kind::Anime) => {
                "{title}< ({year})>< [tvdbid-{tvdb}]>/Season {season:02}/{title}< ({year})> - {sxe}< - {episode_title}>"
            }
            (_, Kind::Movie) => "{title}< ({year})>/{title}< ({year})>< - {edition}>< - {resolution}>< - part{part}>",
            (_, Kind::Episode | Kind::Anime) => ep,
            (_, Kind::Music) => "{album_artist}</{album}< ({year})>>/<{disc}-><{track:02} - >{title}",
            (_, Kind::MusicVideo) => "{artist}/{artist} - {title}< ({year})>",
            (_, Kind::Audiobook) => "{artist}/{title}< ({year})>/<{track:02} - >{chapter}",
            (_, Kind::Game) => {
                "{console}/{title}< ({region})>< ({languages})>< (Disc {disc})>< ({revision})>< {flags}>"
            }
            (_, Kind::Disc) => "{title}< ({year})>/{title}< ({year})>< - Disc {disc}>",
            (_, Kind::Creator) => "{channel}</{playlist}>/<{date} - >{title}< [{video_id}]>",
            (_, Kind::Book) => "<{artist}/><{artist} - >{title}< {track:03}>< ({year})>",
            (_, Kind::Other) => "{title}",
        };
        if self == Style::InPlace { full.rsplit('/').next().unwrap_or(full) } else { full }
    }
}

/// Ready-made file names for a kind, the usual one first. Folders aren't part of them.
pub fn ready_made(kind: Kind) -> &'static [&'static str] {
    match kind {
        Kind::Episode | Kind::Anime => &[
            "{title}< ({year})> - {sxe}< - {episode_title}>",
            "{title} - {sxe}< - {episode_title}>",
            "{title}< ({year})> - {season}x{episode:02}< - {episode_title}>",
            "{title}< ({year})> - {sxe}< - {episode_title}>< - {resolution}>",
            "{title}< ({year})> - {sxe}",
            "{sxe}< - {episode_title}>",
        ],
        Kind::Movie => &[
            "{title}< ({year})>< - {edition}>< - {resolution}>< - part{part}>",
            "{title}< ({year})>< - {edition}>< - part{part}>",
            "{title}< ({year})>< - part{part}>",
            "{title}< - part{part}>",
        ],
        Kind::Music => &["<{disc}-><{track:02} - >{title}", "<{track:02} - ><{artist} - >{title}", "<{artist} - >{title}", "{title}"],
        Kind::Creator => &["<{date} - >{title}< [{video_id}]>", "<{date} - >{title}", "<{channel} - >{title}", "{title}"],
        Kind::Book => &["<{artist} - >{title}< {track:03}>< ({year})>", "{title}< {track:03}>< ({year})>< - {artist}>", "{title}< {track:03}>"],
        _ => &[],
    }
}

/// A pattern's folders with their last `/`, and its file name. A `/` in a part that may be left out belongs to the folders.
pub fn folders_and_name(pattern: &str) -> (&str, &str) {
    let mut at = pattern.rfind('/').map_or(0, |i| i + 1);
    if pattern[at..].starts_with('>') {
        at += 1;
    }
    pattern.split_at(at)
}

/// Every value a pattern can use, with what it is.
pub const FIELDS: &[(&str, &str)] = &[
    ("title", "Movie, show, song, game or video"),
    ("year", "Year"),
    ("season", "Season number"),
    ("episode", "Episode number"),
    ("sxe", "S01E02, or a date or absolute number"),
    ("episode_title", "Episode's title"),
    ("absolute", "Number across the whole show"),
    ("date", "Air or upload date"),
    ("artist", "Artist or author"),
    ("album_artist", "Album's artist"),
    ("album", "Album"),
    ("track", "Track number"),
    ("disc", "Disc number"),
    ("chapter", "Audiobook chapter, else the title"),
    ("console", "Console's name"),
    ("system", "Console's short id"),
    ("region", "Game's region"),
    ("languages", "Game's languages"),
    ("revision", "Game's revision"),
    ("serial", "Disc's serial"),
    ("flags", "Game's other marks"),
    ("channel", "YouTube channel"),
    ("playlist", "Playlist"),
    ("video_id", "YouTube id"),
    ("edition", "Edition"),
    ("part", "Part"),
    ("resolution", "1080p"),
    ("source", "BluRay, WEB-DL"),
    ("video_codec", "x265"),
    ("video_format", "The same as the old name writes it: x.265"),
    ("audio_codec", "AAC"),
    ("channels", "5.1"),
    ("hdr", "HDR, DV"),
    ("group", "Release group"),
    ("imdb", "IMDb id"),
    ("tmdb", "TMDB id"),
    ("tvdb", "TheTVDB id"),
    ("tvmaze", "TVmaze id"),
    ("original", "The file's old name"),
];

fn value(info: &Info, original: &str, name: &str) -> Option<String> {
    let n = |v: Option<u32>| v.map(|v| v.to_string()).unwrap_or_default();
    Some(match name {
        "title" => info.title.clone(),
        "year" => info.year.map(|y| y.to_string()).unwrap_or_default(),
        "season" => n(info.season),
        "episode" => n(info.episode()),
        "sxe" => info.sxe(),
        "episode_title" => info.episode_title.clone(),
        "absolute" => n(info.absolute),
        "date" => info.date.clone(),
        "artist" => info.artist.clone(),
        "album_artist" if !info.album_artist.is_empty() => info.album_artist.clone(),
        "album_artist" => info.artist.clone(),
        "album" => info.album.clone(),
        "track" => n(info.track),
        "disc" => n(info.disc),
        "chapter" if !info.episode_title.is_empty() => info.episode_title.clone(),
        "chapter" => info.title.clone(),
        "console" => crate::consoles::by_id(&info.system).map_or(info.system.clone(), |c| c.name.clone()),
        "system" => info.system.clone(),
        "region" => info.region.clone(),
        "languages" => info.language.clone(),
        "revision" => info.revision.clone(),
        "serial" => info.serial.clone(),
        "flags" => info.flags.clone(),
        "channel" => info.channel.clone(),
        "playlist" => info.playlist.clone(),
        "video_id" => info.video_id.clone(),
        "edition" => info.edition.clone(),
        "part" => n(info.part),
        "resolution" => info.resolution.clone(),
        "source" => info.source.clone(),
        "video_codec" => info.video_codec.clone(),
        "video_format" => info.video_format.clone(),
        "audio_codec" => info.audio_codec.clone(),
        "channels" => info.channels.clone(),
        "hdr" => info.hdr.clone(),
        "group" => info.group.clone(),
        "imdb" | "tmdb" | "tvdb" | "tvmaze" => info.ids.get(name).cloned().unwrap_or_default(),
        "original" => original.to_owned(),
        _ => return None,
    })
}

fn filter(v: String, f: &str) -> Result<String, String> {
    Ok(match f {
        "upper" => v.to_uppercase(),
        "lower" => v.to_lowercase(),
        "dots" => v.replace(' ', "."),
        "underscores" => v.replace(' ', "_"),
        // "Lattice, The"
        "article" => match v.split_once(' ') {
            Some((a @ ("The" | "A" | "An"), rest)) => format!("{rest}, {a}"),
            _ => v,
        },
        "initial" => crate::text::key(&v)
            .chars()
            .next()
            .map_or("#".into(), |c| if c.is_alphabetic() { c.to_uppercase().to_string() } else { "#".into() }),
        _ => match f.strip_prefix('0').or(Some(f)).and_then(|w| w.parse::<usize>().ok()).filter(|w| *w <= 9) {
            Some(w) if v.chars().all(|c| c.is_ascii_digit()) && !v.is_empty() => format!("{v:0>w$}"),
            Some(_) => v,
            None => return Err(format!("“{f}” isn't something a pattern can do")),
        },
    })
}

struct Reader<'a> {
    s: Vec<char>,
    i: usize,
    info: &'a Info,
    original: &'a str,
    chars: &'a Chars,
}

impl Reader<'_> {
    /// Reads to the end, or to the `>` that closes this part. Says whether a value in it was empty.
    fn part(&mut self, nested: bool) -> Result<(String, bool), String> {
        let (mut out, mut empty) = (String::new(), false);
        while self.i < self.s.len() {
            let c = self.s[self.i];
            self.i += 1;
            let next = self.s.get(self.i).copied();
            match c {
                '{' if next == Some('{') => {
                    self.i += 1;
                    out.push('{');
                }
                '}' if next == Some('}') => {
                    self.i += 1;
                    out.push('}');
                }
                '{' => {
                    let end = self.s[self.i..].iter().position(|c| *c == '}').ok_or("A { has no } after it")? + self.i;
                    let inner: String = self.s[self.i..end].iter().collect();
                    self.i = end + 1;
                    let mut bits = inner.split(['|', ':']);
                    let name = bits.next().unwrap_or("").trim();
                    let mut v = value(self.info, self.original, name)
                        .ok_or_else(|| format!("There is no value called “{name}”"))?;
                    for f in bits {
                        v = filter(v, f.trim())?;
                    }
                    empty |= v.trim().is_empty();
                    out.push_str(&self.chars.clean(&v));
                }
                '}' => return Err("A } has no { before it".into()),
                '<' => {
                    let (inner, nothing) = self.part(true)?;
                    if !nothing {
                        out.push_str(&inner);
                    }
                }
                '>' if nested => return Ok((out, empty)),
                '>' => return Err("A > has no < before it".into()),
                // A pattern's own signs, save the one between folders.
                c if c != '/' && ODD.contains(&c) => out.push_str(&self.chars.clean(&c.to_string())),
                c => out.push(c),
            }
        }
        if nested { Err("A < has no > after it".into()) } else { Ok((out, empty)) }
    }
}

/// The new path without its ending, with `/` between folders.
pub fn render(pattern: &str, info: &Info, original: &str) -> Result<String, String> {
    render_with(pattern, info, original, &Chars::default())
}

/// The same, with a say in what becomes of characters most systems can't store.
pub fn render_with(pattern: &str, info: &Info, original: &str, chars: &Chars) -> Result<String, String> {
    let mut r = Reader { s: pattern.chars().collect(), i: 0, info, original, chars };
    let (out, _) = r.part(false)?;
    let parts: Vec<String> =
        out.split('/').map(str::trim).filter(|p| !p.is_empty() && *p != "." && *p != "..").map(str::to_owned).collect();
    let last = parts.len().saturating_sub(1);
    let parts: Vec<String> = parts
        .iter()
        .enumerate()
        .map(|(i, p)| safe_part(p, if i == last { 24 } else { 0 }))
        .filter(|p| !p.is_empty())
        .collect();
    // A name that is only signs is worse than the old one.
    match parts.last() {
        Some(p) if p.chars().any(char::is_alphanumeric) => Ok(parts.join("/")),
        _ => Err("The name would be empty".into()),
    }
}

/// A pattern that also keeps the video format from the old name, unless it has one already.
pub fn keeping_format(pattern: String, kind: Kind) -> String {
    let video = matches!(kind, Kind::Movie | Kind::Episode | Kind::Anime | Kind::MusicVideo | Kind::Creator);
    if !video || ["{video_codec", "{video_format"].iter().any(|f| pattern.contains(f)) {
        return pattern;
    }
    // The number of a part has to stay last: players join parts by it.
    let end = if pattern.ends_with("{part}>") { pattern.rfind('<').unwrap_or(pattern.len()) } else { pattern.len() };
    format!("{}< - {{video_format}}>{}", &pattern[..end], &pattern[end..])
}

/// The pattern for a kind in a style, or a person's own.
pub fn pattern_for(style: Style, kind: Kind, own: &std::collections::BTreeMap<String, String>) -> String {
    match own.get(kind.key()).filter(|p| style == Style::Custom && !p.trim().is_empty()) {
        Some(p) => p.clone(),
        None if style == Style::Custom => Style::Witty.pattern(kind).to_owned(),
        None => style.pattern(kind).to_owned(),
    }
}
