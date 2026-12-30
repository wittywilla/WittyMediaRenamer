//! What is known about one file.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    Movie,
    Episode,
    Anime,
    Music,
    MusicVideo,
    Audiobook,
    Game,
    Disc,
    Creator,
    Book,
    #[default]
    Other,
}

impl Kind {
    pub const ALL: [Kind; 11] = [
        Kind::Movie,
        Kind::Episode,
        Kind::Anime,
        Kind::Music,
        Kind::MusicVideo,
        Kind::Audiobook,
        Kind::Game,
        Kind::Disc,
        Kind::Creator,
        Kind::Book,
        Kind::Other,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Kind::Movie => "Movie",
            Kind::Episode => "TV episode",
            Kind::Anime => "Anime",
            Kind::Music => "Music",
            Kind::MusicVideo => "Music video",
            Kind::Audiobook => "Audiobook",
            Kind::Game => "Game",
            Kind::Disc => "Disc image",
            Kind::Creator => "YouTube / creator",
            Kind::Book => "Book or comic",
            Kind::Other => "Other",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Kind::Movie => "movie",
            Kind::Episode => "episode",
            Kind::Anime => "anime",
            Kind::Music => "music",
            Kind::MusicVideo => "music-video",
            Kind::Audiobook => "audiobook",
            Kind::Game => "game",
            Kind::Disc => "disc",
            Kind::Creator => "creator",
            Kind::Book => "book",
            Kind::Other => "other",
        }
    }

    pub fn from_key(s: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.key() == s)
    }

    pub fn is_series(self) -> bool {
        matches!(self, Kind::Episode | Kind::Anime)
    }

    /// Whether the companion is a `.wittyaudio`.
    pub fn is_audio(self) -> bool {
        matches!(self, Kind::Music | Kind::Audiobook)
    }
}

/// Everything read from a file's name, folders, tags or content, and then corrected by a lookup or by hand.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Info {
    pub kind: Kind,
    /// The movie, show, song, game or video.
    pub title: String,
    pub year: Option<i32>,
    pub season: Option<u32>,
    pub episodes: Vec<u32>,
    /// An episode number counted across the whole show.
    pub absolute: Option<u32>,
    /// `YYYY-MM-DD`: when a daily show aired or a video was put online.
    pub date: String,
    pub episode_title: String,
    pub part: Option<u32>,
    pub edition: String,
    pub resolution: String,
    pub source: String,
    pub video_codec: String,
    /// The same exactly as the file's name writes it: `x.264`, `HEVC`.
    pub video_format: String,
    pub audio_codec: String,
    pub channels: String,
    pub hdr: String,
    pub group: String,
    pub language: String,
    pub artist: String,
    pub album: String,
    pub album_artist: String,
    pub track: Option<u32>,
    pub disc: Option<u32>,
    pub genre: String,
    /// Console id, as WittyPlay names it.
    pub system: String,
    pub region: String,
    pub revision: String,
    /// A game's other brackets, such as `(Beta)`: they tell two dumps apart.
    pub flags: String,
    pub serial: String,
    pub channel: String,
    pub video_id: String,
    pub playlist: String,
    /// `dvd`, `bluray` or empty.
    pub disc_kind: String,
    pub ids: BTreeMap<String, String>,
    /// Another way to read the title, tried when the first finds nothing.
    pub alt_title: String,
    /// 0 to 100: how sure the reading is.
    pub confidence: u8,
    /// Why, in plain words.
    pub notes: Vec<String>,
    /// Must keep its name: an arcade set, or a file another one refers to.
    pub locked: bool,
}

impl Info {
    pub fn episode(&self) -> Option<u32> {
        self.episodes.first().copied()
    }

    /// `S01E02`, `S01E02-E03`, a date, or `012`.
    pub fn sxe(&self) -> String {
        match (self.season, self.episodes.as_slice()) {
            (Some(s), [first, .., last]) => format!("S{s:02}E{first:02}-E{last:02}"),
            (Some(s), [e]) => format!("S{s:02}E{e:02}"),
            _ if !self.date.is_empty() => self.date.clone(),
            _ => self.absolute.map(|a| format!("{a:03}")).unwrap_or_default(),
        }
    }

    pub fn note(&mut self, s: impl Into<String>) {
        let s = s.into();
        if !self.notes.contains(&s) {
            self.notes.push(s);
        }
    }
}
