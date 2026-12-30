//! Decides about one file, and says why in a sentence. Touches nothing: the same answer comes from a trial run.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use wmr_core::convert::Preset;
use wmr_core::{convert, lang, text};

use crate::facts::{Facts, Kind, codec_key, codec_name, figure};
use crate::flow::{Flow, When};
use crate::recipe::{self, Recipe};

/// What a decision needs besides the file: read once, then used for any number of files.
#[derive(Default)]
pub struct Shelf {
    pub presets: Vec<Preset>,
    /// Keys of own encoder options that a person agreed to.
    pub agreed: HashSet<String>,
    /// Seconds since 1970.
    pub now: i64,
}

impl Shelf {
    pub fn new(agreed: HashSet<String>) -> Shelf {
        Shelf { presets: convert::presets(), agreed, now: crate::now() }
    }
}

/// A flow that wasn't used, and the first thing that didn't fit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Passed {
    pub flow: String,
    pub why: String,
}

/// Bytes, as far as they can be told beforehand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Expected {
    pub before: u64,
    pub after: u64,
    pub worst: u64,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Decision {
    /// The flow that fits, if any: its id and name.
    pub flow: Option<(String, String)>,
    /// In one plain sentence.
    pub why: String,
    /// What to do. `None` leaves the file alone.
    pub recipe: Option<Recipe>,
    pub expected: Option<Expected>,
    /// What is lost or different, worth knowing beforehand.
    pub notes: Vec<String>,
    pub passed: Vec<Passed>,
}

impl Decision {
    pub fn leave(why: impl Into<String>) -> Decision {
        Decision { why: why.into(), ..Decision::default() }
    }
    pub fn acts(&self) -> bool {
        self.recipe.is_some()
    }
}

/// Goes through the flows in order. The first whose conditions are all met is the one, also when it then can't be used:
/// a file never quietly falls through to a flow it wasn't meant for.
pub fn decide(f: &Facts, flows: &[Flow], shelf: &Shelf) -> Decision {
    if f.kind == Kind::Other {
        return Decision::leave("Left alone: there is no video or sound in it");
    }
    let mut passed = Vec::new();
    for flow in flows.iter().filter(|f| f.on) {
        let met = match fits(f, flow, shelf.now) {
            Ok(m) => m,
            Err(why) => {
                passed.push(Passed { flow: flow.name.clone(), why });
                continue;
            }
        };
        let mut d = Decision { flow: Some((flow.id.clone(), flow.name.clone())), passed, ..Decision::default() };
        if let Some(p) = flow.problems().first() {
            d.why = format!("Left alone: “{}” fits, but can't be used. {p}", flow.name);
            return d;
        }
        if flow.own_options().is_some_and(|(key, _)| !shelf.agreed.contains(&key)) {
            d.why = format!("Left alone: “{}” fits, but you haven't agreed to its own FFmpeg options yet", flow.name);
            return d;
        }
        match recipe::plan(f, flow, shelf) {
            Err(why) => d.why = format!("Left alone: “{}” fits, but {why}", flow.name),
            Ok(None) => d.why = format!("Left alone: “{}” fits, and the file is that way already", flow.name),
            Ok(Some((r, notes))) => {
                d.expected = r.expected(f, shelf);
                d.why = sentence(&r, &met, d.expected);
                d.recipe = Some(r);
                d.notes = notes;
            }
        }
        return d;
    }
    let why = match passed.as_slice() {
        [] => "Left alone: no recipe is turned on".into(),
        [p] => format!("Left alone: “{}” doesn't fit, as {}", p.flow, p.why),
        [p, rest @ ..] => {
            format!("Left alone: no recipe fits. “{}”: {} (and {} more)", p.flow, p.why, rest.len())
        }
    };
    Decision { why, passed, ..Decision::default() }
}

/// "Would convert with “HEVC, balanced”: H.264 at 25 Mbit/s, over your limit of 8. About 80% smaller"
fn sentence(r: &Recipe, met: &str, e: Option<Expected>) -> String {
    let mut s = format!("Would {}: {met}", r.said());
    if let Some(e) = e.filter(|_| r.encodes()) {
        let sizes = wmr_core::estimate::Sizes { before: e.before, after: e.after, worst: e.worst };
        s += &format!(". Expected {}", sizes.said(false));
    }
    s
}

/// All that is met in words, or the first thing that isn't.
pub fn fits(f: &Facts, flow: &Flow, now: i64) -> Result<String, String> {
    let mut met = String::new();
    for w in &flow.when {
        let (yes, said) = ask(f, w, now);
        match yes {
            Some(true) if said.is_empty() => {}
            Some(true) => {
                if !met.is_empty() {
                    met += if said.starts_with("at ") { " " } else { ", " };
                }
                met += &said;
            }
            _ => return Err(said),
        }
    }
    Ok(if met.is_empty() { "this recipe takes every file".into() } else { met })
}

fn either(any: &[String], name: impl Fn(&str) -> String) -> String {
    let v: Vec<String> = any.iter().map(|a| name(a)).collect();
    match v.as_slice() {
        [] => String::new(),
        [one] => one.clone(),
        [first @ .., last] => format!("{} or {last}", first.join(", ")),
    }
}

/// Between two limits. `None` when the number isn't known.
fn within(n: Option<f64>, over: Option<f64>, under: Option<f64>, what: &str, unit: &str) -> (Option<bool>, String) {
    let Some(n) = n.filter(|n| *n > 0.0) else { return (None, format!("its {what} isn't known")) };
    let near = |l: f64| if figure(n) == figure(l) { format!("{n:.3}") } else { figure(n) };
    if let Some(o) = over.filter(|o| n <= *o) {
        return (Some(false), format!("its {what} of {} {unit} isn't over {}", near(o), figure(o)));
    }
    if let Some(u) = under.filter(|u| n >= *u) {
        return (Some(false), format!("its {what} of {} {unit} isn't under {}", near(u), figure(u)));
    }
    let limit = match (over, under) {
        (Some(o), _) => format!("over your limit of {}", figure(o)),
        (_, Some(u)) => format!("under your limit of {}", figure(u)),
        _ => String::new(),
    };
    (Some(true), format!("{} {unit}, {limit}", near(over.or(under).unwrap_or(0.0))))
}

/// The answer to one question, and the words for it. `None`: it can't be told, which never counts as yes, not even
/// behind a “not”.
pub fn ask(f: &Facts, w: &When, now: i64) -> (Option<bool>, String) {
    match w {
        When::Kind { is } => {
            let word = |k: Kind| match k {
                Kind::Video => "a video",
                Kind::Sound => "music or speech",
                Kind::Other => "something else",
            };
            if f.kind == *is {
                (Some(true), String::new())
            } else {
                (Some(false), format!("it is {}, not {}", word(f.kind), word(*is)))
            }
        }
        When::Codec { any } => {
            let has = match (&f.video, f.sounds.first()) {
                (Some(v), _) => &v.codec,
                (None, Some(s)) => &s.codec,
                _ => return (None, "its codec isn't known".into()),
            };
            if has.is_empty() {
                return (None, "its codec isn't known".into());
            }
            let name = codec_name(&codec_key(has));
            if any.iter().any(|a| codec_key(a) == codec_key(has)) {
                (Some(true), name)
            } else {
                (Some(false), format!("it is {name}, not {}", either(any, |c| codec_name(&codec_key(c)))))
            }
        }
        When::SoundCodec { any } => {
            let hit = f.sounds.iter().find(|s| any.iter().any(|a| codec_key(a) == codec_key(&s.codec)));
            match hit {
                Some(s) => (Some(true), format!("{} sound", codec_name(&codec_key(&s.codec)))),
                None => (Some(false), format!("it has no {} sound", either(any, |c| codec_name(&codec_key(c))))),
            }
        }
        When::Resolution { from, to } => {
            let Some(l) = f.lines() else { return (None, "its resolution isn't known".into()) };
            match (from, to) {
                (Some(m), _) if l < *m => (Some(false), format!("its {l}p is below {m}p")),
                (_, Some(m)) if l > *m => (Some(false), format!("its {l}p is above {m}p")),
                _ => (Some(true), format!("{l}p")),
            }
        }
        When::Bitrate { over, under } => {
            let (a, s) = within(Some(f.kbps() / 1000.0), *over, *under, "bitrate", "Mbit/s");
            (a, if a == Some(true) { format!("at {s}") } else { s })
        }
        When::Size { over, under } => within(Some(f.size as f64 / 1e9), *over, *under, "size", "GB"),
        When::Length { over, under } => within(Some(f.seconds / 60.0), *over, *under, "length", "minutes"),
        When::Hdr { is } => {
            let Some(v) = &f.video else { return (Some(false), "it has no picture".into()) };
            let has = v.hdr != crate::facts::Hdr::No;
            let said = v.hdr.label().to_owned();
            if has == *is { (Some(true), said) } else { (Some(false), format!("it has {said}")) }
        }
        When::Age { over, under } => {
            if f.modified <= 0 || f.modified > now + 86_400 {
                return (None, "its age isn't known".into());
            }
            let d = ((now - f.modified).max(0) / 86_400) as u32;
            let days = |n: u32| if n == 1 { "1 day".to_owned() } else { format!("{n} days") };
            match (over, under) {
                (Some(o), _) if d <= *o => {
                    (Some(false), format!("it was changed {} ago, not over {}", days(d), days(*o)))
                }
                (_, Some(u)) if d >= *u => {
                    (Some(false), format!("it was changed {} ago, not under {}", days(d), days(*u)))
                }
                _ => (Some(true), format!("changed {} ago", days(d))),
            }
        }
        When::Container { any } => {
            let c = f.container.to_uppercase();
            if any.iter().any(|a| a.trim_start_matches('.').eq_ignore_ascii_case(&f.container)) {
                (Some(true), format!("in {c}"))
            } else {
                (Some(false), format!("it is in {c}, not {}", either(any, str::to_uppercase)))
            }
        }
        When::SoundLanguage { any } => language(&f.sounds, any, "sound"),
        When::SubtitleLanguage { any } => language(&f.subtitles, any, "subtitles"),
        When::Channels { over } => {
            let n = f.sounds.iter().map(|s| s.channels).max().unwrap_or(0);
            if n > *over {
                (Some(true), format!("sound with {n} channels"))
            } else {
                (Some(false), format!("its sound has {n} channels, not over {over}"))
            }
        }
        When::Name { has } => {
            let name = f.name();
            let shown = text::printable(has);
            if like(&name.to_lowercase(), &has.to_lowercase()) {
                (Some(true), format!("“{shown}” is in its name"))
            } else {
                (Some(false), format!("“{shown}” isn't in its name"))
            }
        }
        When::Folder { is } => {
            let shown = text::printable(is);
            if in_folder(&f.path.to_string_lossy(), is) {
                (Some(true), format!("in the folder {shown}"))
            } else {
                (Some(false), format!("it isn't in the folder {shown}"))
            }
        }
        When::Not { what } => {
            let (a, said) = ask(f, what, now);
            match a {
                None => (None, said),
                Some(true) if said.is_empty() => (Some(false), "it is of the kind to leave out".into()),
                Some(true) => (Some(false), format!("it is one to leave out: {said}")),
                // What it is instead, for the reasons that name it.
                Some(false) => (Some(true), instead(f, what)),
            }
        }
        When::AnyOf { of } => {
            let all: Vec<_> = of.iter().map(|w| ask(f, w, now)).collect();
            if let Some((_, said)) = all.iter().find(|a| a.0 == Some(true)) {
                return (Some(true), said.clone());
            }
            let unknown = all.iter().any(|a| a.0.is_none());
            let said: Vec<&str> = all.iter().map(|a| a.1.as_str()).collect();
            (if unknown { None } else { Some(false) }, said.join(", and "))
        }
    }
}

fn instead(f: &Facts, w: &When) -> String {
    match w {
        When::Codec { .. } => {
            let c = f.video.as_ref().map(|v| &v.codec).or(f.sounds.first().map(|s| &s.codec));
            c.map(|c| codec_name(&codec_key(c))).unwrap_or_default()
        }
        When::Container { .. } => format!("in {}", f.container.to_uppercase()),
        When::Hdr { .. } => f.video.as_ref().map(|v| v.hdr.label().to_owned()).unwrap_or_default(),
        When::Resolution { .. } => f.lines().map(|l| format!("{l}p")).unwrap_or_default(),
        When::SoundLanguage { any } => format!("no {} sound", either(any, lang::name)),
        When::SubtitleLanguage { any } => format!("no {} subtitles", either(any, lang::name)),
        _ => String::new(),
    }
}

fn language(tracks: &[crate::facts::Track], any: &[String], what: &str) -> (Option<bool>, String) {
    if let Some(t) = tracks.iter().find(|t| any.contains(&t.language)) {
        return (Some(true), format!("{} {what}", lang::name(&t.language)));
    }
    let names = either(any, lang::name);
    if tracks.iter().any(|t| t.language.is_empty()) {
        return (None, format!("it has {what} that doesn't say its language, so it may or may not have {names}"));
    }
    (Some(false), format!("it has no {names} {what}"))
}

/// `*` stands for anything. Without one, the words may stand anywhere.
fn like(name: &str, pattern: &str) -> bool {
    let mut rest = name;
    pattern.split('*').all(|p| match rest.find(p) {
        Some(i) => {
            rest = &rest[i + p.len()..];
            true
        }
        None => false,
    })
}

pub(crate) fn is_whole_path(s: &str) -> bool {
    s.starts_with(['/', '\\']) || s.contains("://") || s.as_bytes().get(1) == Some(&b':')
}

fn in_folder(path: &str, folder: &str) -> bool {
    let cut =
        |s: &str| -> Vec<String> { s.split(['/', '\\']).filter(|p| !p.is_empty()).map(str::to_lowercase).collect() };
    let (mut p, f) = (cut(path), cut(folder));
    p.pop();
    if f.is_empty() {
        return false;
    }
    if is_whole_path(folder) { p.starts_with(&f) } else { p.windows(f.len()).any(|w| w == f) }
}
