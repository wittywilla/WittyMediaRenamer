//! What is done to one file, track by track. Plain data that names tracks and ready choices, never a program or its
//! words: whoever does the job puts those together from what is allowed on their own computer.

use serde::{Deserialize, Serialize};
use wmr_core::convert::{Engine, Preset};
use wmr_core::{estimate, lang};

use crate::decide::{Expected, Shelf};
use crate::facts::{Facts, Hdr, Kind, Track, codec_name};
use crate::flow::{Details, Do, Flow, Keep, Tool};
use crate::health::Depth;
use crate::options;

/// Which part of a computer a job keeps busy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Hands {
    #[default]
    Processor,
    VideoChip,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "how", rename_all = "kebab-case")]
pub enum How {
    /// Nothing is re-encoded.
    Copy,
    Preset {
        name: String,
        tool: Tool,
    },
    Own {
        options: Vec<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Stereo {
    /// The track it is made from.
    pub from: u32,
    pub language: String,
    pub kbps: u32,
}

/// A subtitle track, and what it has to become for the container. Empty: it stays as it is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sub {
    pub index: u32,
    pub becomes: String,
}

/// The new file. Tracks are named by their number in the first one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Make {
    pub how: How,
    /// The new file's ending.
    pub ext: String,
    pub videos: Vec<u32>,
    pub sounds: Vec<u32>,
    pub subtitles: Vec<Sub>,
    pub covers: Vec<u32>,
    pub attached: Vec<u32>,
    pub stereo: Option<Stereo>,
    /// Sound tracks with more than two channels, by their place among the new ones.
    pub surround: Vec<u32>,
    /// The first sound track is to be the one that plays.
    pub first_sound: bool,
    /// The tracks were chosen here. Otherwise the preset chooses, and nothing is known of them beforehand.
    pub chosen: bool,
    pub hdr: Hdr,
}

/// A subtitle that becomes a file of its own.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Out {
    pub index: u32,
    pub ext: String,
    /// What stands between the video's name and the ending: `.en.forced`.
    pub tail: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Recipe {
    pub flow: String,
    pub flow_name: String,
    /// Of the flow as it was then: see [`Flow::digest`].
    pub digest: String,
    pub hands: Hands,
    pub make: Option<Make>,
    pub take_out: Vec<Out>,
    pub details: Option<Details>,
    /// A look for damage that was asked for by itself.
    pub check: Depth,
    pub keep: Keep,
    pub into: String,
}

const TEXT_SUBS: &[&str] = &["subrip", "ass", "ssa", "webvtt", "mov_text", "text"];

/// Works out a flow for a file. `None`: there is nothing left to do. The words are what a person should know.
pub fn plan(f: &Facts, flow: &Flow, shelf: &Shelf) -> Result<Option<(Recipe, Vec<String>)>, String> {
    let mut notes = Vec::new();
    let mut r = Recipe {
        flow: flow.id.clone(),
        flow_name: flow.name.clone(),
        digest: flow.digest(),
        hands: Hands::Processor,
        make: None,
        take_out: Vec::new(),
        details: None,
        check: Depth::None,
        keep: flow.keep.clone(),
        into: flow.into.clone(),
    };
    for a in &flow.act {
        match a {
            Do::WriteDetails { how } => r.details = Some(*how),
            Do::CheckHealth { depth } => r.check = *depth,
            Do::TakeSubtitlesOut { languages } => r.take_out = outs(&f.subtitles, languages),
            _ => {}
        }
    }
    if flow.makes_file() {
        r.make = make(f, flow, shelf, &mut notes)?;
        if let Some(m) = &r.make {
            r.hands = m.hands(shelf)?;
        }
    }
    let idle = r.make.is_none() && r.take_out.is_empty() && r.details.is_none() && r.check == Depth::None;
    Ok((!idle).then_some((r, notes)))
}

fn outs(subs: &[Track], languages: &[String]) -> Vec<Out> {
    let mut out: Vec<Out> = Vec::new();
    for t in subs.iter().filter(|t| languages.is_empty() || languages.contains(&t.language)) {
        if !TEXT_SUBS.contains(&t.codec.as_str()) {
            continue;
        }
        let ext = if matches!(t.codec.as_str(), "ass" | "ssa") { "ass" } else { "srt" };
        let mut tail = if t.language.is_empty() { String::new() } else { format!(".{}", t.language) };
        if t.forced {
            tail += ".forced";
        } else if t.title.to_lowercase().contains("sdh") {
            tail += ".sdh";
        }
        // Two tracks of one language each get a file.
        let n = (1..).find(|n| {
            let tail = numbered(&tail, *n);
            !out.iter().any(|o| o.tail == tail && o.ext == ext)
        });
        out.push(Out { index: t.index, ext: ext.into(), tail: numbered(&tail, n.unwrap_or(1)) });
    }
    out
}

fn numbered(tail: &str, n: usize) -> String {
    if n == 1 { tail.to_owned() } else { format!("{tail}.{n}") }
}

fn make(f: &Facts, flow: &Flow, shelf: &Shelf, notes: &mut Vec<String>) -> Result<Option<Make>, String> {
    let mut how = How::Copy;
    let mut to: Option<String> = None;
    for a in &flow.act {
        match a {
            Do::Convert { preset, with } => how = How::Preset { name: preset.clone(), tool: *with },
            Do::OwnOptions { options, to: w } => {
                how = How::Own { options: options.clone() };
                to = Some(w.ext().into());
            }
            Do::Container { to: w } => to = Some(w.ext().into()),
            _ => {}
        }
    }
    let ready = match &how {
        How::Preset { name, tool } => Some(find(shelf, name, *tool)?),
        _ => None,
    };
    let sound_only = ready.is_some_and(|p| p.group == "Sound" && p.engine == Engine::FFmpeg);
    let whole = |chosen: bool, ext: String, how: How| Make {
        how,
        ext,
        videos: Vec::new(),
        sounds: Vec::new(),
        subtitles: Vec::new(),
        covers: Vec::new(),
        attached: Vec::new(),
        stereo: None,
        surround: Vec::new(),
        first_sound: false,
        chosen,
        hdr: f.video.as_ref().map_or(Hdr::No, |v| v.hdr),
    };
    if f.kind == Kind::Sound {
        // The ready choices for music take care of covers and tags. Its tracks are never picked apart.
        let Some(p) = ready.filter(|_| sound_only) else {
            return Err("it is music, and this recipe is for videos".into());
        };
        if f.sounds.len() > 1 {
            return Err("it has several sound tracks, and only one would be left".into());
        }
        return Ok(Some(whole(false, p.ext.clone(), how)));
    }
    let Some(video) = &f.video else { return Err("there is no picture in it".into()) };
    if sound_only {
        return Err("its preset is for music, and the picture would be lost".into());
    }
    if let Some(p) = ready.filter(|p| p.engine == Engine::HandBrake) {
        lossy_hdr(video.hdr, flow, &how, p)?;
        notes.push("HandBrake's preset chooses which sound and subtitles stay".into());
        return Ok(Some(whole(false, p.ext.clone(), how)));
    }
    let ext = to.or_else(|| ready.map(|p| p.ext.clone())).unwrap_or_else(|| match f.container.as_str() {
        "mp4" | "mov" => "mp4".into(),
        _ => "mkv".into(),
    });
    let mp4 = ext == "mp4";
    let mut m = whole(true, ext, how);

    let (sounds, subs) = tracks(f, flow, notes);
    let same = |a: &[&Track], b: &[Track]| a.iter().map(|t| t.index).eq(b.iter().map(|t| t.index));
    let tracks_same = same(&sounds, &f.sounds) && same(&subs, &f.subtitles);
    m.first_sound = !same(&sounds, &f.sounds) && !sounds.is_empty();
    m.sounds = sounds.iter().map(|t| t.index).collect();
    m.surround = (0u32..).zip(&sounds).filter(|(_, t)| t.channels > 2).map(|(i, _)| i).collect();
    for a in &flow.act {
        if let Do::AddStereo { kbps } = a
            && let Some(from) = sounds.first()
            && !sounds.iter().any(|t| t.channels <= 2 && t.language == from.language)
        {
            m.stereo = Some(Stereo { from: from.index, language: from.language.clone(), kbps: *kbps });
        }
    }
    let already = f.container == m.ext || (mp4 && f.container == "mov");
    if m.how == How::Copy && tracks_same && m.stereo.is_none() && already {
        return Ok(None);
    }
    if m.how != How::Copy && !f.more_videos.is_empty() {
        return Err("it has more than one picture track, and only one would be converted".into());
    }
    m.videos = std::iter::once(video.index).chain(f.more_videos.iter().copied()).collect();
    let p = m.preset_in(&shelf.presets)?;
    let word = |k: &str| after(&p.args, k);
    let copies = |k: &str| word(k).or(word("-c")) == Some("copy");
    if !copies("-c:v") {
        lossy_hdr(video.hdr, flow, &m.how, &p)?;
    }
    if mp4 {
        if copies("-c:v")
            && !["h264", "hevc", "av1", "vp9", "mpeg4", "mpeg2video", "vvc"].contains(&video.codec.as_str())
        {
            return Err(format!("MP4 can't hold {} video", codec_name(&video.codec)));
        }
        const HOLDS: &[&str] = &["aac", "mp3", "mp2", "ac3", "eac3", "alac", "opus", "flac", "dts"];
        if let Some(t) = sounds.iter().find(|t| copies("-c:a") && !HOLDS.contains(&t.codec.as_str())) {
            return Err(format!("MP4 can't hold {} sound", codec_name(&t.codec)));
        }
    }
    let mut left = 0;
    for t in subs {
        let c = t.codec.as_str();
        let text = TEXT_SUBS.contains(&c);
        let becomes = match () {
            () if mp4 && c == "mov_text" => "",
            () if mp4 && text => "mov_text",
            () if !mp4 && matches!(c, "mov_text" | "text") => "srt",
            () if !mp4 && (text || matches!(c, "hdmv_pgs_subtitle" | "dvd_subtitle" | "dvb_subtitle")) => "",
            () => {
                left += 1;
                continue;
            }
        };
        if mp4 && matches!(c, "ass" | "ssa") {
            notes.push("Styled subtitles lose their look in MP4".into());
        }
        m.subtitles.push(Sub { index: t.index, becomes: becomes.into() });
    }
    if left > 0 {
        let what = if left == 1 { "1 subtitle track".into() } else { format!("{left} subtitle tracks") };
        notes.push(format!("{what} can't be kept in {}", m.ext.to_uppercase()));
    }
    if mp4 {
        m.covers = f.covers.clone();
        if !f.attached.is_empty() {
            notes.push("Attached fonts can't be kept in MP4".into());
        }
    } else {
        m.attached = f.attached.clone();
        if !f.covers.is_empty() {
            notes.push("The cover picture inside the file isn't carried over".into());
        }
    }
    notes.dedup();
    Ok(Some(m))
}

/// What stays of the sound and the subtitles, in which order.
fn tracks<'a>(f: &'a Facts, flow: &Flow, notes: &mut Vec<String>) -> (Vec<&'a Track>, Vec<&'a Track>) {
    let mut sounds: Vec<&Track> = f.sounds.iter().collect();
    let mut subs: Vec<&Track> = f.subtitles.iter().collect();
    let keep = |t: &&Track, l: &[String], unknown: bool| l.contains(&t.language) || (unknown && t.language.is_empty());
    let place = |t: &&Track, l: &[String]| l.iter().position(|x| *x == t.language).unwrap_or(usize::MAX);
    for a in &flow.act {
        let left: Option<Vec<&Track>> = match a {
            Do::KeepSound { languages, unknown } => {
                Some(sounds.iter().copied().filter(|t| keep(t, languages, *unknown)).collect())
            }
            Do::DropSound { languages } => {
                Some(sounds.iter().copied().filter(|t| !languages.contains(&t.language)).collect())
            }
            _ => None,
        };
        if let Some(l) = left {
            if l.is_empty() && !sounds.is_empty() {
                notes.push("No sound would be left, so all of it stays".into());
            } else {
                sounds = l;
            }
        }
        match a {
            Do::KeepSubtitles { languages, unknown } => subs.retain(|t| keep(t, languages, *unknown)),
            Do::DropSubtitles { languages } => subs.retain(|t| !languages.contains(&t.language)),
            _ => {}
        }
    }
    for a in &flow.act {
        match a {
            Do::OrderSound { languages } => sounds.sort_by_key(|t| place(t, languages)),
            Do::OrderSubtitles { languages } => subs.sort_by_key(|t| place(t, languages)),
            _ => {}
        }
    }
    (sounds, subs)
}

fn lossy_hdr(hdr: Hdr, flow: &Flow, how: &How, p: &Preset) -> Result<(), String> {
    if hdr == Hdr::No || !flow.keep.same_hdr {
        return Ok(());
    }
    if hdr == Hdr::DolbyVision {
        return Err("it has Dolby Vision, which would be lost".into());
    }
    let codec = after(&p.args, "-c:v").unwrap_or("");
    let ten = p.args.iter().any(|a| a.contains("p10")) && !p.args.iter().any(|a| a.contains("format=yuv420p"));
    if p.engine == Engine::HandBrake || codec.contains("264") || (!ten && !matches!(how, How::Copy)) {
        return Err(format!("it has {}, which would be lost", hdr.label()));
    }
    Ok(())
}

fn after<'a>(args: &'a [String], key: &str) -> Option<&'a str> {
    args.windows(2).find(|w| w[0] == key).map(|w| w[1].as_str())
}

fn engine(t: Tool) -> Engine {
    match t {
        Tool::Ffmpeg => Engine::FFmpeg,
        Tool::Handbrake => Engine::HandBrake,
    }
}

fn find<'a>(shelf: &'a Shelf, name: &str, tool: Tool) -> Result<&'a Preset, String> {
    among(&shelf.presets, name, tool)
}

fn among<'a>(all: &'a [Preset], name: &str, tool: Tool) -> Result<&'a Preset, String> {
    let hit = all.iter().find(|p| p.engine == engine(tool) && p.name == name);
    hit.ok_or_else(|| format!("there is no preset “{}” on this computer", wmr_core::text::printable(name)))
}

impl Make {
    /// The preset that makes exactly these tracks, for [`wmr_core::convert::run`].
    pub fn preset(&self) -> Result<Preset, String> {
        self.preset_in(&wmr_core::convert::presets())
    }

    /// Only one subtitle track, as a file of its own.
    pub fn subtitle(o: &Out) -> Preset {
        let codec = if o.ext == "ass" { "ass" } else { "srt" };
        Preset {
            engine: Engine::FFmpeg,
            group: "Subtitles".into(),
            name: "Subtitle".into(),
            about: String::new(),
            ext: o.ext.clone(),
            args: vec!["-map".into(), format!("0:{}", o.index), "-c:s".into(), codec.into()],
            file: None,
        }
    }

    fn preset_in(&self, all: &[Preset]) -> Result<Preset, String> {
        let mut p = match &self.how {
            How::Preset { name, tool } => among(all, name, *tool)?.clone(),
            How::Copy => blank("-c copy".split(' ').map(str::to_owned).collect()),
            How::Own { options } => {
                // Looked at again here: this may have come from another computer.
                if let Some(bad) = options::problems(options).first() {
                    return Err(bad.clone());
                }
                let mut a = options.clone();
                for k in ["-c:v", "-c:a"] {
                    if after(&a, k).is_none() {
                        a.extend([k.to_owned(), "copy".to_owned()]);
                    }
                }
                blank(a)
            }
        };
        if !self.chosen {
            return Ok(p);
        }
        // The preset's own choice of tracks makes room for the numbers.
        let mut rest = Vec::new();
        let mut it = p.args.iter();
        while let Some(a) = it.next() {
            if matches!(a.as_str(), "-map" | "-map_chapters" | "-map_metadata" | "-movflags") {
                it.next();
            } else if a == "-vf" && !self.covers.is_empty() {
                // A cover is copied, and what is copied can't be filtered.
                rest.push("-filter:v:0".into());
            } else {
                rest.push(a.clone());
            }
        }
        let mut a: Vec<String> = Vec::new();
        let mut put = |k: String, v: String| a.extend([k, v]);
        let map = |i: &u32| ("-map".to_owned(), format!("0:{i}"));
        let stereo = self.stereo.as_ref().map(|s| s.from);
        let subs = self.subtitles.iter().map(|s| &s.index);
        let all =
            self.videos.iter().chain(&self.covers).chain(&self.sounds).chain(&stereo).chain(subs).chain(&self.attached);
        all.map(map).for_each(|(k, v)| put(k, v));
        put("-map_chapters".into(), "0".into());
        put("-map_metadata".into(), "0".into());
        a.append(&mut rest);
        // What is said of one track goes over what was said of all, so it comes last.
        let mut put = |k: String, v: &str| a.extend([k, v.to_owned()]);
        let sound = |a: &[String]| after(a, "-c:a").or(after(a, "-c")).unwrap_or("copy").to_owned();
        let codec = sound(&p.args);
        for i in &self.surround {
            if codec == "libopus" {
                // It refuses the way AC-3 and DTS place the back speakers.
                put(format!("-filter:a:{i}"), "aformat=channel_layouts=7.1|6.1|5.1|5.0|quad|3.0|stereo|mono");
            }
        }
        if let Some(s) = &self.stereo {
            let n = self.sounds.len();
            put(format!("-c:a:{n}"), "aac");
            put(format!("-ac:a:{n}"), "2");
            put(format!("-b:a:{n}"), &format!("{}k", s.kbps));
            put(format!("-metadata:s:a:{n}"), "title=Stereo");
            put(format!("-disposition:a:{n}"), "0");
        }
        if self.first_sound {
            for i in 0..self.sounds.len() {
                put(format!("-disposition:a:{i}"), if i == 0 { "+default" } else { "-default" });
            }
        }
        for (i, s) in self.subtitles.iter().enumerate() {
            put(format!("-c:s:{i}"), if s.becomes.is_empty() { "copy" } else { &s.becomes });
        }
        for i in 0..self.covers.len() {
            let n = self.videos.len() + i;
            put(format!("-c:v:{n}"), "copy");
            put(format!("-disposition:v:{n}"), "attached_pic");
        }
        if !self.attached.is_empty() {
            put("-c:t".into(), "copy");
        }
        if self.ext == "mp4" {
            put("-movflags".into(), "+faststart");
        }
        p.args = a;
        p.ext.clone_from(&self.ext);
        Ok(p)
    }

    fn hands(&self, shelf: &Shelf) -> Result<Hands, String> {
        let p = self.preset_in(&shelf.presets)?;
        let c = after(&p.args, "-c:v").unwrap_or("");
        let chip = ["_videotoolbox", "_nvenc", "_qsv", "_amf", "_vaapi"].iter().any(|e| c.ends_with(e));
        // HandBrake names them in a preset's name, if anywhere.
        let named = p.engine == Engine::HandBrake
            && ["VideoToolbox", "NVENC", "QSV", "VCN", "VCE", "MF"].iter().any(|w| p.name.contains(w));
        Ok(if chip || named { Hands::VideoChip } else { Hands::Processor })
    }

    pub fn encodes(&self) -> bool {
        self.how != How::Copy
    }
}

fn blank(args: Vec<String>) -> Preset {
    Preset {
        engine: Engine::FFmpeg,
        group: "No quality loss".into(),
        name: "Tracks".into(),
        about: String::new(),
        ext: String::new(),
        args,
        file: None,
    }
}

/// As if the file only had the tracks that stay: what the new one is measured against.
pub fn kept(f: &Facts, m: &Make) -> Facts {
    if !m.chosen {
        return f.clone();
    }
    let mut k = f.clone();
    k.sounds.retain(|t| m.sounds.contains(&t.index));
    let gone: f64 = f.sounds.iter().filter(|t| !m.sounds.contains(&t.index)).map(|t| t.kbps).sum();
    let bytes = (gone * 1000.0 / 8.0 * f.seconds) as u64;
    // What is said about a track's rate can be wrong: never more than most of the file.
    k.size = f.size.saturating_sub(bytes.min(f.size / 10 * 9));
    k
}

impl Recipe {
    pub fn encodes(&self) -> bool {
        self.make.as_ref().is_some_and(Make::encodes)
    }

    pub fn expected(&self, f: &Facts, shelf: &Shelf) -> Option<Expected> {
        let m = self.make.as_ref()?;
        let p = m.preset_in(&shelf.presets).ok()?;
        let s = estimate::of(&kept(f, m).measured(), &p).ok()?;
        let more = m.stereo.as_ref().map_or(0, |s| (f64::from(s.kbps) * 125.0 * f.seconds) as u64);
        Some(Expected { before: f.size, after: s.after + more, worst: s.worst + more })
    }

    /// What it does, in a few words: "convert with “HEVC, balanced” and leave out 2 tracks".
    pub fn said(&self) -> String {
        let mut v: Vec<String> = Vec::new();
        if let Some(m) = &self.make {
            v.push(match &m.how {
                How::Preset { name, .. } => format!("convert with “{name}”"),
                How::Own { .. } => "convert with the recipe's own options".into(),
                How::Copy => format!("write a new {} without re-encoding", m.ext.to_uppercase()),
            });
            if let Some(s) = &m.stereo {
                let l = if s.language.is_empty() { String::new() } else { format!("{} ", lang::name(&s.language)) };
                v.push(format!("add a {l}stereo track"));
            }
        }
        if !self.take_out.is_empty() {
            let n = self.take_out.len();
            v.push(if n == 1 { "take 1 subtitle out".into() } else { format!("take {n} subtitles out") });
        }
        if self.details.is_some() {
            v.push("write its details".into());
        }
        match self.check {
            Depth::None => {}
            Depth::Quick => v.push("look for damage quickly".into()),
            Depth::Full => v.push("look through all of it for damage".into()),
        }
        match v.as_slice() {
            [] => "do nothing".into(),
            [one] => one.clone(),
            [first @ .., last] => format!("{} and {last}", first.join(", ")),
        }
    }
}
