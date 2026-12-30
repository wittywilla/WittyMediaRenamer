//! Subtitles for the languages and types a person wants, matched to each video by themselves, and what is adjusted
//! about them: when they show, and how the text looks.

use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::model::Info;
use crate::subs::Sub;
use crate::{disk, lang};

/// What a subtitle is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Type {
    #[default]
    Full,
    Sdh,
    Forced,
}

impl Type {
    pub const ALL: [Type; 3] = [Type::Full, Type::Sdh, Type::Forced];
    pub fn label(self) -> &'static str {
        match self {
            Type::Full => "Everything said",
            Type::Sdh => "With sounds (SDH)",
            Type::Forced => "Foreign parts only",
        }
    }
    pub fn about(self) -> &'static str {
        match self {
            Type::Full => "All that is said, for those who don't know the language",
            Type::Sdh => "Also who speaks, music and noises, for the deaf and hard of hearing",
            Type::Forced => "Only the parts in another language than the rest, often called “forced”",
        }
    }
    pub fn of(x: &Sub) -> Type {
        match (x.forced, x.hearing_impaired) {
            (true, _) => Type::Forced,
            (_, true) => Type::Sdh,
            _ => Type::Full,
        }
    }
    /// The word for it in a `.wittyinfo`.
    pub fn word(self) -> &'static str {
        match self {
            Type::Full => "full",
            Type::Sdh => "sdh",
            Type::Forced => "forced",
        }
    }
}

/// One subtitle that every video should have.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Want {
    pub language: String,
    pub kind: Type,
}

impl Want {
    /// "English", "Japanese with sounds (SDH)".
    pub fn label(&self) -> String {
        let l = lang::name(&self.language);
        match self.kind {
            Type::Full => l,
            k => format!("{l}, {}", k.label().to_lowercase().replace("(sdh)", "(SDH)")),
        }
    }
}

/// Each language with each type, the languages in the order they are wanted.
pub fn wants(languages: &[String], types: &[Type]) -> Vec<Want> {
    let types = if types.is_empty() { &[Type::Full][..] } else { types };
    let mut out: Vec<Want> = Vec::new();
    for l in languages {
        for k in types {
            let w = Want { language: l.clone(), kind: *k };
            if !out.contains(&w) {
                out.push(w);
            }
        }
    }
    out
}

/// Why one was chosen, and whether that is enough to save it without a person's check.
#[derive(Debug, Clone, PartialEq)]
pub struct Pick {
    pub sub: Sub,
    pub sure: bool,
    pub why: &'static str,
}

/// The best for what is wanted, out of what a search found (the best first).
pub fn pick(want: &Want, all: &[Sub], file: &str, info: &Info) -> Option<Pick> {
    pick_after(want, all, file, info, &[])
}

/// The same, without those that were turned down.
pub fn pick_after(want: &Want, all: &[Sub], file: &str, info: &Info, not: &[String]) -> Option<Pick> {
    let of =
        |k: Type| all.iter().filter(move |s| s.language == want.language && Type::of(s) == k && !not.contains(&s.id));
    let right = of(want.kind).next();
    // One with sounds does for someone who wants all that is said, but it is for them to say so. Foreign parts are
    // never taken for the whole, nor the whole for them.
    let near = || match want.kind {
        Type::Full => of(Type::Sdh).next(),
        Type::Sdh => of(Type::Full).next(),
        Type::Forced => None,
    };
    let (sub, kind_fits) = right.map(|s| (s, true)).or_else(|| near().map(|s| (s, false)))?;
    let key = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    let (release, name) = (key(&sub.release), key(file));
    let has = |v: &str| !v.is_empty() && release.contains(&key(v));
    let source = has(&info.source) || info.source == "WEB-DL" && release.contains("web");
    let (sure, why) = if !kind_fits {
        (
            false,
            if want.kind == Type::Full {
                "Only one with sounds was found"
            } else {
                "Only one without sounds was found"
            },
        )
    } else if sub.machine {
        (false, "Translated by a program")
    } else if sub.exact {
        (true, "Made for exactly this file")
    } else if !name.is_empty() && release == name {
        (true, "Made for a file of this name")
    } else if has(&info.group) && source {
        (true, "Made for the same release")
    } else if has(&info.group) || source {
        (false, "Made for a similar release. Check that the times fit")
    } else {
        (false, "The title fits. Check that the times fit")
    };
    Some(Pick { sub: sub.clone(), sure, why })
}

/// Whether the text is in the letters of its language, where that can be told.
pub fn letters_fit(language: &str, text: &str) -> bool {
    let count = |f: fn(char) -> bool| text.chars().filter(|c| f(*c)).count();
    let all = count(char::is_alphabetic);
    if all < 40 {
        return true;
    }
    let kana = count(|c| ('\u{3040}'..='\u{30FF}').contains(&c));
    let han = count(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c));
    let hangul = count(|c| ('\u{AC00}'..='\u{D7AF}').contains(&c));
    let cyrillic = count(|c| ('\u{0400}'..='\u{04FF}').contains(&c));
    let arabic = count(|c| ('\u{0600}'..='\u{06FF}').contains(&c));
    let hebrew = count(|c| ('\u{0590}'..='\u{05FF}').contains(&c));
    let greek = count(|c| ('\u{0370}'..='\u{03FF}').contains(&c));
    let thai = count(|c| ('\u{0E00}'..='\u{0E7F}').contains(&c));
    let latin = count(|c| c.is_alphabetic() && c < '\u{0250}');
    let part = |n: usize| n * 5 >= all;
    match language {
        "ja" => kana * 10 >= all,
        "zh" => part(han) && kana * 20 < all,
        "ko" => part(hangul),
        "ru" | "uk" | "bg" | "be" | "mk" => part(cyrillic),
        "ar" | "fa" | "ur" => part(arabic),
        "he" => part(hebrew),
        "el" => part(greek),
        "th" => part(thai),
        "en" | "es" | "fr" | "de" | "it" | "pt" | "nl" | "sv" | "da" | "no" | "fi" | "pl" | "cs" | "sk" | "hu"
        | "ro" | "hr" | "sl" | "et" | "lv" | "lt" | "tr" | "id" | "ms" | "vi" | "ca" | "is" => latin * 2 >= all,
        _ => true,
    }
}

/// What a video has already.
#[derive(Debug, Clone, PartialEq)]
pub struct Has {
    pub want: Want,
    pub place: Place,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Inside,
    Beside,
    Video,
}

impl Place {
    pub fn label(self) -> &'static str {
        match self {
            Place::Inside => "inside the .wittyinfo file",
            Place::Beside => "beside the video",
            Place::Video => "in the video itself",
        }
    }
}

/// The subtitles there are: in the `.wittyinfo`, in files beside the video, and text tracks in the video itself.
pub fn has(video: &Path) -> Vec<Has> {
    let mut out: Vec<Has> = saved(video)
        .into_iter()
        .map(|s| Has { want: Want { language: s.language, kind: s.kind }, place: Place::Inside })
        .collect();
    let stem = video.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    for e in video.parent().and_then(|d| disk::read_dir(d).ok()).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        let Some(rest) = n.strip_prefix(&stem).filter(|r| r.starts_with('.')) else { continue };
        if !crate::detect::SUBTITLE.contains(&crate::text::ext_of(&n).as_str()) {
            continue;
        }
        let words: Vec<String> = rest.split('.').map(str::to_lowercase).collect();
        let any = |all: &[&str]| words.iter().any(|w| all.contains(&w.as_str()));
        let kind = if any(&["forced", "foreign"]) {
            Type::Forced
        } else if any(&["sdh", "cc", "hi"]) {
            Type::Sdh
        } else {
            Type::Full
        };
        let language = words.iter().filter(|w| *w != "hi" && *w != "cc").find_map(|w| lang::code(w)).unwrap_or("und");
        out.push(Has { want: Want { language: language.into(), kind }, place: Place::Beside });
    }
    let text = |c: &str| matches!(c, "ass" | "ssa" | "subrip" | "mov_text" | "text" | "webvtt");
    for t in crate::probe::ffprobe(video).map(|v| crate::subs::tracks(&v)).unwrap_or_default() {
        if text(&t.codec) {
            let low = t.title.to_lowercase();
            let kind = if t.forced || low.contains("forced") {
                Type::Forced
            } else if low.contains("sdh") {
                Type::Sdh
            } else {
                Type::Full
            };
            out.push(Has { want: Want { language: t.language, kind }, place: Place::Video });
        }
    }
    out
}

// ------------------------------------------------------------------ When it shows

/// Seconds to show a subtitle later, after its times were multiplied.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Timing {
    pub offset: f64,
    pub rate: f64,
}

impl Default for Timing {
    fn default() -> Self {
        Timing { offset: 0.0, rate: 1.0 }
    }
}

/// The text with other times, for players that know nothing of a saved offset. Lines that would end before the start
/// are kept at the start.
pub fn retimed(text: &str, t: Timing) -> String {
    if t == Timing::default() {
        return text.to_owned();
    }
    crate::text::rx!(TIME, r"(?:(\d{1,3}):)?(\d{2}):(\d{2})([.,])(\d{2,3})");
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let times = if line.contains("-->") {
            2
        } else if line.starts_with("Dialogue:") || line.starts_with("Comment:") {
            2
        } else {
            out.push_str(line);
            continue;
        };
        out.push_str(&TIME.replacen(line, times, |c: &regex::Captures<'_>| {
            let n = |i: usize| c.get(i).map_or(0.0, |m| m.as_str().parse::<f64>().unwrap_or(0.0));
            let parts = 10f64.powi(c[5].len() as i32);
            let s = (n(1) * 3600.0 + n(2) * 60.0 + n(3) + n(5) / parts) * t.rate + t.offset;
            let all = (s.max(0.0) * parts).round() as u64;
            let p = parts as u64;
            let (whole, rest) = (all / p, all % p);
            // As many digits as there were: each kind of file has its own way to write a time.
            let hours = c.get(1).map_or(0, |m| m.len());
            let head = if hours > 0 || whole >= 3600 {
                format!("{:0w$}:", whole / 3600, w = hours.max(1))
            } else {
                String::new()
            };
            format!("{head}{:02}:{:02}{}{rest:0w$}", whole / 60 % 60, whole % 60, &c[4], w = c[5].len())
        }));
    }
    out
}

/// A line of a subtitle and when it shows, for reading it through.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub at: f64,
    /// When it goes away.
    pub until: f64,
    pub text: String,
}

/// The lines of an `.srt`, `.vtt` or `.ass`, without their marks.
pub fn lines(text: &str, most: usize) -> Vec<Line> {
    crate::text::rx!(CUE, r"^\s*(?:(\d{1,3}):)?(\d{2}):(\d{2})[.,](\d{1,3})\s*-->\s*(?:(\d{1,3}):)?(\d{2}):(\d{2})[.,](\d{1,3})");
    crate::text::rx!(SAID, r"^Dialogue:[^,]*,\s*(\d{1,3}):(\d{2}):(\d{2})\.(\d{1,3}),\s*(\d{1,3}):(\d{2}):(\d{2})\.(\d{1,3}),(?:[^,]*,){6}(.*)$");
    crate::text::rx!(MARKS, r"<[^>]{0,200}>|\{[^}]{0,2000}\}");
    // The first of the four numbers of a time.
    let time = |c: &regex::Captures<'_>, k: usize| {
        let n = |i: usize| c.get(k + i).map_or(0.0, |m| m.as_str().parse::<f64>().unwrap_or(0.0));
        n(0) * 3600.0 + n(1) * 60.0 + n(2) + n(3) / 10f64.powi(c[k + 3].len() as i32)
    };
    let plain = |s: &str| {
        let s = MARKS.replace_all(s, "").replace("\\N", " ").replace("\\n", " ").replace("\\h", " ");
        crate::vet::harmless(s.trim())
    };
    let mut out: Vec<Line> = Vec::new();
    let mut open = false;
    for l in text.lines() {
        if let Some(c) = CUE.captures(l) {
            if out.len() >= most {
                break;
            }
            out.push(Line { at: time(&c, 1), until: time(&c, 5), text: String::new() });
            open = true;
        } else if let Some(c) = SAID.captures(l) {
            if out.len() >= most {
                break;
            }
            out.push(Line { at: time(&c, 1), until: time(&c, 5), text: plain(&c[9]) });
            open = false;
        } else if l.trim().is_empty() {
            open = false;
        } else if open && let Some(x) = out.last_mut() {
            let more = plain(l);
            if !x.text.is_empty() && !more.is_empty() {
                x.text.push(' ');
            }
            x.text.push_str(&more);
        }
    }
    out.retain(|l| !l.text.is_empty());
    out
}

// ------------------------------------------------------------------ How it looks

/// How the text looks. What isn't set is left to the player.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    /// Against the usual size.
    pub size: f32,
    pub font: String,
    pub bold: bool,
    pub italic: bool,
    pub colour: [u8; 3],
    pub outline: f32,
    pub outline_colour: [u8; 3],
    pub shadow: bool,
    pub background: [u8; 3],
    pub background_opacity: f32,
    /// How far up the picture.
    pub height: f32,
}

impl Default for Look {
    fn default() -> Self {
        Look {
            size: 1.0,
            font: "sans".into(),
            bold: false,
            italic: false,
            colour: [255; 3],
            outline: 0.08,
            outline_colour: [0; 3],
            shadow: true,
            background: [0; 3],
            background_opacity: 0.0,
            height: 0.05,
        }
    }
}

pub const FONTS: [(&str, &str); 5] =
    [("sans", "Plain"), ("serif", "Book"), ("mono", "Typewriter"), ("rounded", "Rounded"), ("casual", "Handwritten")];

const STYLE: &str = "subtitle-look";

impl Look {
    fn style(&self) -> Value {
        let hex = |c: [u8; 3]| format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]);
        let round = |v: f32, lo: f32, hi: f32| (f64::from(v.clamp(lo, hi)) * 1000.0).round() / 1000.0;
        json!({
            "id": STYLE,
            "size": round(self.size, 0.5, 3.0),
            "font": self.font,
            "bold": self.bold,
            "italic": self.italic,
            "colour": hex(self.colour),
            "outline": self.outline > 0.0,
            "outlineWidth": round(self.outline, 0.0, 0.3),
            "outlineColour": hex(self.outline_colour),
            "shadow": self.shadow,
            "background": hex(self.background),
            "backgroundOpacity": round(self.background_opacity, 0.0, 1.0),
            "height": round(self.height, 0.0, 1.0),
        })
    }

    fn read(v: &Value) -> Look {
        let d = Look::default();
        let hex = |k: &str, or: [u8; 3]| {
            let s = v[k].as_str().and_then(|s| s.strip_prefix('#')).filter(|s| s.len() == 6 && s.is_ascii());
            let n = s.and_then(|s| u32::from_str_radix(s, 16).ok());
            n.map_or(or, |n| [(n >> 16) as u8, (n >> 8) as u8, n as u8])
        };
        let num = |k: &str, or: f32| v[k].as_f64().map_or(or, |n| n as f32);
        let on = |k: &str, or: bool| v[k].as_bool().unwrap_or(or);
        Look {
            size: num("size", d.size),
            font: v["font"].as_str().unwrap_or(&d.font).to_owned(),
            bold: on("bold", false),
            italic: on("italic", false),
            colour: hex("colour", d.colour),
            outline: if on("outline", true) { num("outlineWidth", d.outline) } else { 0.0 },
            outline_colour: hex("outlineColour", d.outline_colour),
            shadow: on("shadow", d.shadow),
            background: hex("background", d.background),
            background_opacity: num("backgroundOpacity", d.background_opacity),
            height: num("height", d.height),
        }
    }
}

/// Puts the look among the file's styles and gives its id.
pub(crate) fn put_look(m: &mut Map<String, Value>, look: &Look) -> &'static str {
    let access = m.entry("access").or_insert_with(|| json!({}));
    if let Some(a) = access.as_object_mut() {
        let list = a.entry("subtitleStyles").or_insert_with(|| json!([]));
        if let Some(l) = list.as_array_mut() {
            l.retain(|s| s["id"] != STYLE);
            l.push(look.style());
        }
    }
    STYLE
}

// ------------------------------------------------------------------ What is saved

/// A subtitle in a video's `.wittyinfo`.
#[derive(Debug, Clone, PartialEq)]
pub struct Saved {
    pub file: String,
    pub language: String,
    pub kind: Type,
    pub timing: Timing,
    pub default: bool,
    pub look: Option<Look>,
}

pub fn saved(video: &Path) -> Vec<Saved> {
    let Ok((p, _)) = crate::metadata::open(&video.with_extension("wittyinfo"), &witty_format::WITTYINFO) else {
        return Vec::new();
    };
    let styles = p.doc.get("/access/subtitleStyles").and_then(Value::as_array).cloned().unwrap_or_default();
    let all = p.doc.get("/subtitles").and_then(Value::as_array).into_iter().flatten();
    all.filter_map(|s| {
        Some(Saved {
            file: s["file"].as_str()?.to_owned(),
            language: s["language"].as_str().and_then(lang::code).unwrap_or("und").to_owned(),
            kind: match s["kind"].as_str() {
                Some("forced" | "signs") => Type::Forced,
                Some("sdh") => Type::Sdh,
                _ => Type::Full,
            },
            timing: Timing { offset: s["offset"].as_f64().unwrap_or(0.0), rate: s["rate"].as_f64().unwrap_or(1.0) },
            default: s["default"] == true,
            look: s["style"].as_str().and_then(|id| styles.iter().find(|x| x["id"] == id)).map(Look::read),
        })
    })
    .collect()
}

/// The fields of a subtitle's entry that a person can change.
pub(crate) fn mark(e: &mut Map<String, Value>, t: Timing, default: bool, style: Option<&str>) {
    let round = |v: f64| (v * 1_000_000.0).round() / 1_000_000.0;
    let mut put = |k: &str, v: Option<Value>| match v {
        Some(v) => drop(e.insert(k.into(), v)),
        None => drop(e.shift_remove(k)),
    };
    put("offset", (t.offset != 0.0).then(|| round(t.offset.clamp(-600.0, 600.0)).into()));
    put("rate", (t.rate != 1.0).then(|| round(t.rate.clamp(0.5, 2.0)).into()));
    put("default", default.then(|| true.into()));
    put("style", style.map(Into::into));
}

/// Changes when a saved subtitle shows, whether it comes first, and how it looks.
pub fn adjust(video: &Path, file: &str, t: Timing, default: bool, look: Option<&Look>) -> Result<(), String> {
    let path = video.with_extension("wittyinfo");
    let (mut p, _) = crate::metadata::open(&path, &witty_format::WITTYINFO)?;
    let mut hit = false;
    p.change(|m| {
        let style = look.map(|l| put_look(m, l));
        let list = m.get_mut("subtitles").and_then(Value::as_array_mut).into_iter().flatten();
        for e in list.filter_map(Value::as_object_mut).filter(|e| e.get("file").is_some_and(|f| f == file)) {
            mark(e, t, default, style);
            hit = true;
        }
    })
    .map_err(|e| e.to_string())?;
    if !hit {
        return Err("That subtitle isn't in the .wittyinfo file any more".into());
    }
    crate::metadata::save(&path, p, &mut crate::metadata::Written::default())
}

/// The text of a saved subtitle.
pub fn read_saved(video: &Path, file: &str) -> Result<String, String> {
    let (p, _) = crate::metadata::open(&video.with_extension("wittyinfo"), &witty_format::WITTYINFO)?;
    p.files.get(file).map(|b| crate::subs::to_utf8(b)).ok_or_else(|| "It isn't there any more".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[allow(clippy::field_reassign_with_default)]
    fn sub(id: &str, language: &str, release: &str) -> Sub {
        let mut s = Sub::default();
        (s.id, s.language, s.release) = (id.into(), language.into(), release.into());
        s
    }

    #[test]
    fn each_language_and_type_gets_its_own() {
        let w = wants(&["en".into(), "ja".into(), "en".into()], &[Type::Full, Type::Sdh]);
        assert_eq!(
            w.iter().map(Want::label).collect::<Vec<_>>(),
            ["English", "English, with sounds (SDH)", "Japanese", "Japanese, with sounds (SDH)"]
        );
        assert_eq!(wants(&["en".into()], &[]).len(), 1);

        let info = Info { group: "GRP".into(), source: "WEB-DL".into(), ..Info::default() };
        let mut sdh = sub("b", "en", "Lantern.S01E02.WEB.h264-GRP");
        sdh.hearing_impaired = true;
        let mut forced = sub("c", "ja", "x");
        forced.forced = true;
        let all = [sdh, sub("a", "en", "Lantern.S01E02.WEB.h264-GRP"), sub("d", "en", "Other"), forced];
        let go =
            |w: &Want, not: &[String]| pick_after(w, &all, "lantern s01e02", &info, not).map(|p| (p.sub.id, p.sure));
        assert_eq!(go(&w[0], &[]), Some(("a".into(), true)));
        assert_eq!(go(&w[1], &[]), Some(("b".into(), true)));
        // The next one after those that were turned down, and never sure of a guess.
        assert_eq!(go(&w[0], &["a".into()]), Some(("d".into(), false)));
        assert_eq!(go(&w[0], &["a".into(), "d".into()]), Some(("b".into(), false)));
        // Foreign parts are not the whole.
        assert_eq!(go(&w[2], &[]), None);
    }

    #[test]
    fn letters_of_another_language_are_seen() {
        let en = "This is a line of plain English that goes on for a while, to be sure.";
        let ja = "これは日本語の字幕です。とても長い文章なので、何語かすぐに分かります。そうでしょう、きっとそうです。";
        assert!(letters_fit("en", en) && !letters_fit("ja", en));
        assert!(letters_fit("ja", ja) && !letters_fit("en", ja) && !letters_fit("zh", ja));
        assert!(letters_fit("ja", "OK"));
    }

    #[test]
    fn times_are_moved_in_every_kind() {
        let t = Timing { offset: -1.5, rate: 1.0 };
        let srt = "1\n00:00:01,000 --> 00:01:02,250\nAt 00:00:09,000 sharp\n";
        assert_eq!(retimed(srt, t), "1\n00:00:00,000 --> 00:01:00,750\nAt 00:00:09,000 sharp\n");
        assert_eq!(
            retimed("00:59.500 --> 59:59.900\n", Timing { offset: 1.0, rate: 1.0 }),
            "01:00.500 --> 1:00:00.900\n"
        );
        let ass = "Dialogue: 0,0:00:10.00,0:00:12.50,Default,,0,0,0,,{\\i1}Hello\\Nthere, you\n";
        assert_eq!(
            retimed(ass, Timing { offset: 0.0, rate: 2.0 }),
            ass.replace("10.00", "20.00").replace("12.50", "25.00")
        );
        assert_eq!(retimed(srt, Timing::default()), srt);
        assert_eq!(lines(ass, 9), [Line { at: 10.0, until: 12.0, text: "Hello there, you".into() }]);
        assert_eq!(
            lines("1\n00:00:01,500 --> 00:00:02,000\n<i>One</i>\ntwo\n\n2\n00:01:00,000 --> 00:01:01,000\nThree\n", 9),
            [Line { at: 1.5, until: 2.0, text: "One two".into() }, Line { at: 60.0, until: 61.0, text: "Three".into() }]
        );
    }

    #[test]
    fn a_look_is_read_as_it_was_written() {
        let l = Look {
            size: 1.5,
            colour: [255, 238, 0],
            font: "rounded".into(),
            outline: 0.1,
            bold: true,
            ..Look::default()
        };
        assert_eq!(Look::read(&l.style()), l);
    }
}
