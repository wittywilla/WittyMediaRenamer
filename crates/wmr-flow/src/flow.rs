//! Flows: which files, what to do with them, and what must be true of the result. Plain JSON that can be passed on.
//!
//! A flow that came from someone else is a stranger's. So a flow has no way to run a program, to name a place on the
//! disk to write to, or to replace an original: where results go and whether originals make room for them is set for
//! each watched folder on this computer ([`crate::watch::Folder`]), never in a flow.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use wmr_core::{lang, text};

use crate::facts::Kind;
use crate::health::Depth;
use crate::options;

/// A question about a file. All of a flow's questions must be answered with yes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "if", rename_all = "kebab-case", deny_unknown_fields)]
pub enum When {
    /// In a folder: a whole path, or the name of a folder on the way, such as `Kids` or `Shows/Old`.
    Folder {
        is: String,
    },
    Kind {
        is: Kind,
    },
    /// One of these video codecs, or for music one of these sound codecs.
    Codec {
        any: Vec<String>,
    },
    /// A sound track in one of these codecs.
    SoundCodec {
        any: Vec<String>,
    },
    /// Lines of the picture, such as 1080. Both ends count.
    Resolution {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to: Option<u32>,
    },
    /// The whole file's, in Mbit/s.
    Bitrate {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        over: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        under: Option<f64>,
    },
    Hdr {
        is: bool,
    },
    /// In GB.
    Size {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        over: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        under: Option<f64>,
    },
    /// Days since the file was last changed.
    Age {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        over: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        under: Option<u32>,
    },
    /// Minutes.
    Length {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        over: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        under: Option<f64>,
    },
    /// `mkv`, `mp4`, `avi`, `ts`…
    Container {
        any: Vec<String>,
    },
    /// It has sound in one of these languages. Two letters.
    SoundLanguage {
        any: Vec<String>,
    },
    SubtitleLanguage {
        any: Vec<String>,
    },
    /// The most channels a sound track has.
    Channels {
        over: u32,
    },
    /// A part of the file's name. `*` stands for anything.
    Name {
        has: String,
    },
    Not {
        what: Box<When>,
    },
    AnyOf {
        of: Vec<When>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Tool {
    #[default]
    Ffmpeg,
    Handbrake,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Wrap {
    Mkv,
    Mp4,
}

impl Wrap {
    pub fn ext(self) -> &'static str {
        match self {
            Wrap::Mkv => "mkv",
            Wrap::Mp4 => "mp4",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Details {
    Witty,
    Standard,
    Both,
}

/// One thing to do. The order they stand in doesn't matter: all of it becomes one conversion.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Do {
    /// With a ready choice, by its name.
    Convert {
        preset: String,
        #[serde(default)]
        with: Tool,
    },
    /// Only sound in these languages stays. When none of it is, all of it stays.
    KeepSound {
        languages: Vec<String>,
        /// Tracks that don't say their language stay too.
        #[serde(default = "yes")]
        unknown: bool,
    },
    DropSound {
        languages: Vec<String>,
    },
    KeepSubtitles {
        languages: Vec<String>,
        #[serde(default = "yes")]
        unknown: bool,
    },
    DropSubtitles {
        languages: Vec<String>,
    },
    /// Sound in these languages comes first, in this order.
    OrderSound {
        languages: Vec<String>,
    },
    OrderSubtitles {
        languages: Vec<String>,
    },
    /// A stereo track beside surround sound, when there is none.
    AddStereo {
        #[serde(default = "stereo_rate")]
        kbps: u32,
    },
    /// Text subtitles as files beside the video. No languages: all.
    TakeSubtitlesOut {
        #[serde(default)]
        languages: Vec<String>,
    },
    /// Another container. Picture and sound stay as they are, unless there is a preset too.
    Container {
        to: Wrap,
    },
    WriteDetails {
        how: Details,
    },
    /// Look for damage. Alone, nothing else is done.
    CheckHealth {
        depth: Depth,
    },
    /// FFmpeg's own options for picture and sound. Only from a list of harmless ones, and only once a person on this
    /// computer has agreed to them.
    OwnOptions {
        options: Vec<String>,
        to: Wrap,
    },
}

fn yes() -> bool {
    true
}
fn stereo_rate() -> u32 {
    192
}

/// What must be true of the result. Otherwise it is thrown away and the original stays.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Keep {
    /// At least this many percent smaller.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub smaller_by: Option<f64>,
    pub not_larger: bool,
    /// How the result is looked through for damage.
    pub check: Depth,
    pub same_length: bool,
    /// HDR and Dolby Vision must not get lost.
    pub same_hdr: bool,
}

impl Default for Keep {
    fn default() -> Keep {
        Keep { smaller_by: None, not_larger: false, check: Depth::Quick, same_length: true, same_hdr: true }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Flow {
    pub id: String,
    pub name: String,
    pub about: String,
    pub on: bool,
    /// Higher goes first in the queue.
    pub priority: i32,
    pub when: Vec<When>,
    #[serde(rename = "then")]
    pub act: Vec<Do>,
    pub keep: Keep,
    /// A folder within the one for results, such as `Small`. Never a path that leads elsewhere.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub into: String,
}

const FORMAT: &str = "wittymediarenamer-flows";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Book {
    format: String,
    version: u32,
    flows: Vec<Flow>,
}

/// Readable text to pass on. What only concerns this computer isn't in a flow, so nothing has to be left out, but for
/// whole paths in a `folder` question: see [`names_paths`].
pub fn export(flows: &[Flow]) -> String {
    let b = Book { format: FORMAT.into(), version: 1, flows: flows.to_vec() };
    serde_json::to_string_pretty(&b).unwrap_or_default() + "\n"
}

/// Folders of this computer that would be told to others with these flows.
pub fn names_paths(flows: &[Flow]) -> Vec<String> {
    fn walk(w: &When, out: &mut Vec<String>) {
        match w {
            When::Folder { is } if crate::decide::is_whole_path(is) => out.push(is.clone()),
            When::Not { what } => walk(what, out),
            When::AnyOf { of } => of.iter().for_each(|w| walk(w, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    flows.iter().flat_map(|f| &f.when).for_each(|w| walk(w, &mut out));
    out
}

const MOST_BYTES: usize = 1 << 20;
const MOST_FLOWS: usize = 100;
const MOST_PARTS: usize = 60;

/// Reads flows someone passed on. Each is off, has a new id, and is refused whole when anything in it isn't right:
/// half a flow could do what nobody meant.
pub fn import(json: &str) -> Result<Vec<Flow>, String> {
    if json.len() > MOST_BYTES {
        return Err("This is far too large for a file of recipes".into());
    }
    let b: Book = serde_json::from_str(json.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("This isn't a file of recipes, or it asks for something that isn't known here: {e}"))?;
    if b.format != FORMAT {
        return Err("This isn't a file of recipes".into());
    }
    if b.version != 1 {
        return Err("This file is from a newer version of the program".into());
    }
    if b.flows.len() > MOST_FLOWS {
        return Err(format!("There are more than {MOST_FLOWS} recipes in it"));
    }
    let clip = |s: &str, most: usize| -> String { text::printable(s).trim().chars().take(most).collect() };
    b.flows
        .into_iter()
        .map(|mut f| {
            f.on = false;
            f.id = new_id();
            (f.name, f.about) = (clip(&f.name, 100), clip(&f.about, 1000));
            match f.problems().first() {
                Some(p) => Err(format!("“{}” can't be used: {p}", f.name)),
                None => Ok(f),
            }
        })
        .collect()
}

/// An id that no other flow has.
pub fn new_id() -> String {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!("f{:x}-{:x}-{n}", jiff::Timestamp::now().as_microsecond(), std::process::id())
}

/// A folder's name that stays within the folder it is put in.
fn plain_folder(s: &str) -> bool {
    s.is_empty()
        || (s.len() <= 200
            && s.split('/').count() <= 5
            && s.split('/')
                .all(|p| !p.is_empty() && !p.starts_with([' ', '.']) && !p.ends_with([' ', '.']) && text::safe(p) == p))
}

impl Flow {
    pub fn new(name: &str) -> Flow {
        Flow { id: new_id(), name: name.into(), on: true, ..Flow::default() }
    }

    /// Changes when the flow does something else, not when it only gets another name.
    pub fn digest(&self) -> String {
        let j = serde_json::to_string(&(&self.act, &self.keep, &self.into)).unwrap_or_default();
        hex(&Sha256::digest(j.as_bytes())[..12])
    }

    /// The encoder options someone wrote, and the key a person's consent is kept under.
    pub fn own_options(&self) -> Option<(String, &[String])> {
        self.act.iter().find_map(|a| match a {
            Do::OwnOptions { options, .. } => {
                let j = serde_json::to_string(options).unwrap_or_default();
                Some((hex(&Sha256::digest(j.as_bytes())), options.as_slice()))
            }
            _ => None,
        })
    }

    /// Why it can't be used, each in a sentence. Empty when it can.
    pub fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.name.trim().is_empty() {
            out.push("It has no name".into());
        }
        if self.act.is_empty() {
            out.push("It doesn't say what to do".into());
        }
        if self.act.len() > MOST_PARTS || self.when.len() > MOST_PARTS {
            out.push("It has far too many parts".into());
            return out;
        }
        if !plain_folder(&self.into) {
            out.push("Its folder for results must be a plain name within the chosen folder".into());
        }
        if self.keep.smaller_by.is_some_and(|p| !(0.0..100.0).contains(&p)) {
            out.push("“At least smaller” must be from 0 to 99 percent".into());
        }
        let mut parts = 0;
        self.when.iter().for_each(|w| question(w, 0, &mut parts, &mut out));
        self.acts(&mut out);
        out.dedup();
        out
    }

    fn acts(&self, out: &mut Vec<String>) {
        let mut seen = std::collections::HashSet::new();
        for a in &self.act {
            if !seen.insert(std::mem::discriminant(a)) {
                out.push("It asks for the same thing twice".into());
            }
            match a {
                Do::Convert { preset, .. } if preset.is_empty() || preset.len() > 200 || preset.starts_with('-') => {
                    out.push("Its preset has no proper name".into());
                }
                Do::KeepSound { languages, .. }
                | Do::DropSound { languages }
                | Do::KeepSubtitles { languages, .. }
                | Do::DropSubtitles { languages }
                | Do::OrderSound { languages }
                | Do::OrderSubtitles { languages } => {
                    if languages.is_empty() && !matches!(a, Do::KeepSubtitles { .. }) {
                        out.push("A step about languages names none".into());
                    }
                    tongues(languages, out);
                }
                Do::TakeSubtitlesOut { languages } => tongues(languages, out),
                Do::AddStereo { kbps } if !(48..=512).contains(kbps) => {
                    out.push("A stereo track takes from 48 to 512 kbit/s".into());
                }
                Do::OwnOptions { options, .. } => out.extend(options::problems(options)),
                _ => {}
            }
        }
        let has = |f: fn(&Do) -> bool| self.act.iter().any(f);
        let makes = has(|a| matches!(a, Do::Convert { .. }));
        if makes && has(|a| matches!(a, Do::OwnOptions { .. })) {
            out.push("It has a preset and options of its own: only one can be used".into());
        }
        if has(|a| matches!(a, Do::OwnOptions { .. })) && has(|a| matches!(a, Do::Container { .. })) {
            out.push("It names the container twice".into());
        }
        let hb = has(|a| matches!(a, Do::Convert { with: Tool::Handbrake, .. }));
        if hb && has(|a| changes_tracks(a) || matches!(a, Do::Container { .. })) {
            out.push("HandBrake's presets choose tracks and container themselves: use one of FFmpeg's for this".into());
        }
    }

    /// What a person should know before they turn it on.
    pub fn warnings(&self) -> Vec<String> {
        let mut out = Vec::new();
        if let Some((_, o)) = self.own_options() {
            out.push(format!(
                "It passes options of its own to FFmpeg: {}. Only those for picture and sound are let through, but \
                 they can ruin the quality or take very long. Agree only if you know what they do",
                text::printable(&o.join(" "))
            ));
        }
        if self.makes_file() {
            if self.keep.check == Depth::None {
                out.push(
                    "It doesn't check results for damage. Where originals are replaced, a quick check is done anyway"
                        .into(),
                );
            }
            if !self.keep.same_length {
                out.push(
                    "It accepts results of another length. Where originals are replaced, they are refused anyway"
                        .into(),
                );
            }
            if !self.keep.same_hdr {
                out.push("It accepts that HDR gets lost".into());
            }
        }
        if self.when.is_empty() {
            out.push("It has no conditions, so it takes every file".into());
        }
        out
    }

    /// Whether a new video or sound file comes out of it.
    pub fn makes_file(&self) -> bool {
        self.act.iter().any(|a| {
            changes_tracks(a) || matches!(a, Do::Convert { .. } | Do::Container { .. } | Do::OwnOptions { .. })
        })
    }
}

fn changes_tracks(a: &Do) -> bool {
    matches!(
        a,
        Do::KeepSound { .. }
            | Do::DropSound { .. }
            | Do::KeepSubtitles { .. }
            | Do::DropSubtitles { .. }
            | Do::OrderSound { .. }
            | Do::OrderSubtitles { .. }
            | Do::AddStereo { .. }
    )
}

fn tongues(l: &[String], out: &mut Vec<String>) {
    if l.len() > 100 {
        out.push("It names far too many languages".into());
    } else if let Some(x) = l.iter().find(|x| lang::code(x) != Some(x.as_str())) {
        let x: String = text::printable(x).chars().take(30).collect();
        out.push(format!("“{x}” isn't a language's two letters"));
    }
}

fn question(w: &When, deep: usize, parts: &mut usize, out: &mut Vec<String>) {
    *parts += 1;
    if deep > 4 || *parts > MOST_PARTS {
        out.push("Its conditions are too many or lie too deep in each other".into());
        return;
    }
    let good = |n: &Option<f64>| n.is_none_or(|n| n.is_finite() && (0.0..1e9).contains(&n));
    let ends = |a: bool, b: bool, out: &mut Vec<String>| {
        if !a && !b {
            out.push("A condition has no limit in it".into());
        }
    };
    match w {
        When::Bitrate { over, under } | When::Size { over, under } | When::Length { over, under } => {
            if !good(over) || !good(under) {
                out.push("A limit isn't a sensible number".into());
            }
            ends(over.is_some(), under.is_some(), out);
        }
        When::Age { over, under } => ends(over.is_some(), under.is_some(), out),
        When::Resolution { from, to } => ends(from.is_some(), to.is_some(), out),
        When::Codec { any } | When::SoundCodec { any } | When::Container { any } => {
            if any.is_empty() || any.len() > 100 || any.iter().any(|c| c.is_empty() || c.len() > 40) {
                out.push("A condition about codecs or containers names none, or too many".into());
            }
        }
        When::SoundLanguage { any } | When::SubtitleLanguage { any } => {
            if any.is_empty() {
                out.push("A condition about languages names none".into());
            }
            tongues(any, out);
        }
        When::Folder { is } | When::Name { has: is } => {
            if is.trim().is_empty() || is.len() > 2000 {
                out.push("A condition about names is empty or far too long".into());
            }
        }
        When::Not { what } => question(what, deep + 1, parts, out),
        When::AnyOf { of } => {
            if of.is_empty() {
                out.push("“Any of” has nothing in it".into());
            }
            of.iter().for_each(|w| question(w, deep + 1, parts, out));
        }
        When::Kind { .. } | When::Hdr { .. } | When::Channels { .. } => {}
    }
}

pub(crate) fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

/// Flows to begin with. All are off: a person chooses.
pub fn ready() -> Vec<Flow> {
    let list = |l: &[&str]| l.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
    let video = When::Kind { is: Kind::Video };
    let hevc = || Do::Convert { preset: "HEVC, balanced".into(), with: Tool::Ffmpeg };
    let flow = |id: &str, name: &str, about: &str, when: Vec<When>, act: Vec<Do>, keep: Keep| Flow {
        id: format!("ready-{id}"),
        name: name.into(),
        about: about.into(),
        when,
        act,
        keep,
        ..Flow::default()
    };
    let smaller = |p: f64| Keep { smaller_by: Some(p), ..Keep::default() };
    vec![
        flow(
            "smaller",
            "Shrink huge videos",
            "Very large videos become much smaller and look the same. A new one is only kept when it is at least 20% smaller.",
            vec![
                video.clone(),
                When::Not { what: Box::new(When::Codec { any: list(&["hevc", "av1", "vp9"]) }) },
                When::Bitrate { over: Some(8.0), under: None },
            ],
            vec![hevc()],
            smaller(20.0),
        ),
        flow(
            "old",
            "Fix old formats",
            "Old kinds of video, such as DivX and WMV, become new ones that players still know. Never larger than before.",
            vec![video.clone(), When::Codec { any: list(&["mpeg1video", "mpeg2video", "mpeg4", "vc1", "wmv3"]) }],
            vec![hevc()],
            Keep { not_larger: true, ..Keep::default() },
        ),
        flow(
            "container",
            "Tidy up recordings",
            "Recordings and other odd file types (TS, AVI, FLV, MOV) become MKV. Picture and sound stay exactly the same.",
            vec![video.clone(), When::Container { any: list(&["ts", "avi", "flv", "mov", "mpg"]) }],
            vec![Do::Container { to: Wrap::Mkv }],
            Keep::default(),
        ),
        flow(
            "languages",
            "Only my languages",
            "Leaves out sound and subtitles in other languages. It begins with English: choose yours under Edit.",
            vec![video.clone(), When::SoundLanguage { any: list(&["en"]) }],
            vec![
                Do::KeepSound { languages: list(&["en"]), unknown: true },
                Do::KeepSubtitles { languages: list(&["en"]), unknown: true },
            ],
            Keep { not_larger: true, ..Keep::default() },
        ),
        flow(
            "stereo",
            "Clear sound on small speakers",
            "Adds a stereo track to videos that only have surround sound, for phones and TVs.",
            vec![video.clone(), When::Channels { over: 2 }],
            vec![Do::AddStereo { kbps: 192 }],
            Keep::default(),
        ),
        flow(
            "everywhere",
            "Make copies that play everywhere",
            "Makes an MP4 that any TV, phone or browser plays. HDR videos are left alone.",
            vec![
                video.clone(),
                When::Hdr { is: false },
                When::Not { what: Box::new(When::Codec { any: list(&["h264"]) }) },
            ],
            vec![Do::Convert { preset: "H.264, 1080p".into(), with: Tool::Ffmpeg }],
            Keep::default(),
        ),
        flow(
            "health",
            "Look for damage",
            "Plays every file through without showing it, and lists those with damage. Changes nothing.",
            vec![],
            vec![Do::CheckHealth { depth: Depth::Full }],
            Keep::default(),
        ),
    ]
}
