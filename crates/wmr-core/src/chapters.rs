//! Chapters and parts to skip: read from the video, from a file beside it, or from people's databases, and saved where
//! WittyMediaServer reads them, in the video itself, or both.

use crate::disk;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};
use witty_format::{Package, WITTYINFO, convert};

use crate::lookup::Found;
use crate::model::{Info, Kind};
use crate::net::{self, Ask, enc};
use crate::settings::Settings;
use crate::text::ext_of;

/// A named point, or a part to skip.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Mark {
    pub start: f64,
    pub end: Option<f64>,
    pub title: String,
    /// Empty for a chapter, else the format's word: `intro`, `recap`, `credits`, `preview`, `postcredits`, `sponsor`.
    pub segment: String,
    pub certainty: Option<f64>,
}

/// How a list was found to fit this file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Fit {
    /// Made from this very file.
    Exact,
    /// Another copy with the same running time.
    Runtime,
    /// The right title, but its copy isn't known: the times may be off.
    #[default]
    Title,
}

impl Fit {
    pub fn label(self) -> &'static str {
        match self {
            Fit::Exact => "This exact file",
            Fit::Runtime => "Same running time",
            Fit::Title => "Same title: check the times",
        }
    }
}

/// A list from one source.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Set {
    pub source: String,
    /// An SPDX id, or the source's own name for its terms.
    pub license: String,
    pub link: String,
    pub fit: Fit,
    pub note: String,
    pub marks: Vec<Mark>,
    /// What was odd about the list before it was tidied, as a sentence and the value: for [`crate::vet::chapters`].
    pub odd: Vec<(String, String)>,
}

impl Set {
    pub fn chapters(&self) -> usize {
        self.marks.iter().filter(|m| m.segment.is_empty()).count()
    }
    pub fn segments(&self) -> usize {
        self.marks.len() - self.chapters()
    }
    fn tidy(mut self, length: Option<f64>) -> Option<Set> {
        // What is taken out here is still told: it says something about the rest.
        let doubts: Vec<_> = crate::vet::chapters(&self, length).into_iter().map(|d| (d.what, d.value)).collect();
        // SponsorBlock lists by votes, not by time.
        self.odd.extend(doubts.into_iter().filter(|(w, _)| self.source != "SponsorBlock" || !w.contains("in order")));
        self.marks.truncate(MOST_MARKS);
        // What starts after the end is for another cut.
        self.marks.retain(|m| {
            m.start >= 0.0
                && m.start.is_finite()
                && length.is_none_or(|l| m.start < l + 1.0)
                && m.end.is_none_or(|e| e > m.start)
        });
        if let Some(l) = length {
            self.marks.iter_mut().for_each(|m| m.end = m.end.map(|e| e.min(l)));
        }
        self.marks.sort_by(|a, b| a.start.total_cmp(&b.start));
        (!self.marks.is_empty()).then_some(self)
    }
}

/// More than any video has.
const MOST_MARKS: usize = 5000;

fn num(v: &Value) -> Option<f64> {
    // "nan" and "inf" are read as numbers too.
    v.as_f64().or_else(|| v.as_str()?.parse().ok()).filter(|n| n.is_finite())
}

fn is_plain(t: &str) -> bool {
    crate::text::rx!(
        PLAIN,
        r"(?i)^\s*(?:(?:chapter|kapitel|chapitre|capitulo|scene)?[\s._-]*\d*|\d\d:\d\d:\d\d[.\d]*)\s*$"
    );
    PLAIN.is_match(t)
}

/// The video's own chapters.
pub fn embedded(probe: &Value) -> Vec<Mark> {
    probe["chapters"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(i, c)| {
            Some(Mark {
                start: num(&c["start_time"])?,
                end: num(&c["end_time"]),
                title: c["tags"]["title"]
                    .as_str()
                    .filter(|t| !t.trim().is_empty())
                    .map_or_else(|| format!("Chapter {}", i + 1), str::to_owned),
                ..Mark::default()
            })
        })
        .collect()
}

fn clock(s: &str) -> Option<f64> {
    let mut t = 0.0;
    let parts: Vec<&str> = s.trim().split(':').collect();
    if parts.len() > 3 || s.len() > 40 || !s.trim().bytes().all(|b| b.is_ascii_digit() || b":.,".contains(&b)) {
        return None;
    }
    for p in parts {
        let v: f64 = p.replace(',', ".").parse().ok()?;
        t = t * 60.0 + v;
    }
    Some(t)
}

/// Reads a chapter file: Matroska XML, FFmpeg's metadata, OGM text, WebVTT, yt-dlp's `.info.json`, Kodi's EDL, or plain
/// lines of "12:34 Name", as in a video's description.
pub fn parse(data: &[u8], ext: &str) -> Result<Vec<Mark>, String> {
    let of = |v: Vec<convert::chapters::Chapter>| {
        v.into_iter()
            .map(|c| Mark { start: c.start, end: c.end, title: c.title, ..Mark::default() })
            .collect::<Vec<_>>()
    };
    let text = crate::subs::to_utf8(data);
    let t = text.trim_start();
    let out: Vec<Mark> = if t.starts_with(";FFMETADATA") {
        of(convert::chapters::ffmetadata(text.as_bytes()).map_err(|e| e.to_string())?.0)
    } else if t.starts_with('<') {
        of(convert::chapters::matroska(text.as_bytes()).map_err(|e| e.to_string())?.0)
    } else if t.starts_with('{') {
        let v: Value = serde_json::from_str(t).map_err(|e| e.to_string())?;
        v["chapters"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|c| {
                Some(Mark {
                    start: num(&c["start_time"])?,
                    end: num(&c["end_time"]),
                    title: c["title"].as_str()?.to_owned(),
                    ..Mark::default()
                })
            })
            .collect()
    } else if ext == "edl" {
        t.lines()
            .filter_map(|l| {
                let f: Vec<&str> = l.split_whitespace().collect();
                let segment = match *f.get(2)? {
                    "3" => "commercial",
                    "0" => "custom",
                    _ => return None,
                };
                Some(Mark { start: clock(f[0])?, end: clock(f[1]), segment: segment.into(), ..Mark::default() })
            })
            .collect()
    } else if t.starts_with("WEBVTT") {
        crate::text::rx!(CUE, r"(?m)^\s*([\d:.]+)\s+-->\s+([\d:.]+).*\r?\n(.+)");
        CUE.captures_iter(t)
            .filter_map(|m| {
                Some(Mark { start: clock(&m[1])?, end: clock(&m[2]), title: m[3].trim().to_owned(), ..Mark::default() })
            })
            .collect()
    } else {
        crate::text::rx!(OGM, r"(?mi)^\s*CHAPTER(\d+)=([\d:.,]+)\s*\r?\n\s*CHAPTER\d+NAME=(.*?)\s*$");
        let ogm: Vec<Mark> = OGM
            .captures_iter(t)
            .filter_map(|m| Some(Mark { start: clock(&m[2])?, title: m[3].to_owned(), ..Mark::default() }))
            .collect();
        if ogm.is_empty() {
            crate::text::rx!(
                LINE,
                r"(?m)^[\s\-•*(\[]*((?:\d{1,2}:)?\d{1,3}:\d{2}(?:[.,]\d{1,3})?)[)\]]?[\s,;|–—-]+(\S.*?)\s*$"
            );
            LINE.captures_iter(t)
                .filter_map(|m| {
                    Some(Mark { start: clock(&m[1])?, title: m[2].trim_matches('"').to_owned(), ..Mark::default() })
                })
                .collect()
        } else {
            ogm
        }
    };
    let out: Vec<Mark> =
        out.into_iter().filter(|m| m.start.is_finite() && m.end.is_none_or(f64::is_finite)).take(MOST_MARKS).collect();
    if out.is_empty() { Err("There are no chapters in this file".into()) } else { Ok(out) }
}

/// Lists at hand without asking anyone: the video's own, and files beside it.
pub fn local(video: &Path, probe: Option<&Value>) -> Vec<Set> {
    let mut out = Vec::new();
    let length = probe.and_then(|p| num(&p["format"]["duration"]));
    let own = probe.map(embedded).unwrap_or_default();
    if !own.is_empty() {
        let note = if own.iter().all(|m| is_plain(&m.title)) { "Without names" } else { "" };
        out.push(Set {
            source: "The video itself".into(),
            fit: Fit::Exact,
            note: note.into(),
            marks: own,
            ..Set::default()
        });
    }
    let stem = video.file_stem().unwrap_or_default().to_string_lossy();
    for tail in [
        ".chapters.xml",
        ".chapters.txt",
        "-chapters.xml",
        "-chapters.txt",
        ".ffmeta",
        ".chapters.vtt",
        ".edl",
        ".info.json",
    ] {
        let p = video.with_file_name(format!("{stem}{tail}"));
        if let Some(marks) = crate::probe::read_small(&p, 16 << 20).and_then(|b| parse(&b, &ext_of(tail)).ok()) {
            out.extend(Set { source: format!("{stem}{tail}"), fit: Fit::Exact, marks, ..Set::default() }.tidy(length));
        }
    }
    out
}

fn seg(v: &Value, word: &str, scale: f64) -> Option<Mark> {
    let start = num(&v["start_ms"]).unwrap_or(0.0) * scale;
    let end = num(&v["end_ms"]).map(|e| e * scale);
    v.is_object().then(|| Mark {
        start,
        end,
        segment: word.into(),
        certainty: num(&v["confidence"]),
        ..Mark::default()
    })
}

/// The id a source says is the show's or movie's.
fn id<'a>(info: &'a Info, found: Option<&'a Found>, k: &str) -> Option<&'a str> {
    info.ids.get(k).or_else(|| found?.ids.get(k)).map(String::as_str).filter(|v| !v.is_empty())
}

fn chapterdb(
    st: &Settings,
    video: &Path,
    info: &Info,
    found: Option<&Found>,
    length: f64,
) -> Result<Option<Set>, String> {
    let (hash, size) = crate::subs::movie_hash(video).ok_or("The file is too small to look up")?;
    let series = info.kind.is_series();
    let int = |k: &str| id(info, found, k).and_then(|v| v.parse::<u64>().ok());
    let mut title = json!({"media_type": if series { "episode" } else { "movie" }, "name": info.title, "year": info.year, "tmdb_id": int("tmdb"), "tvdb_id": int("tvdb"), "imdb_id": id(info, found, "imdb")});
    if series {
        title["season"] = info.season.into();
        title["episode"] = info.episode().or(info.absolute).into();
    }
    let body = json!({"file_hash": format!("{hash:016x}"), "file_size": size, "duration_ms": (length * 1000.0) as u64, "title": title});
    let key = st.chapterdb_key.trim();
    let v = match net::ask_json(&Ask {
        url: "https://chapterdb.net/v1/match",
        headers: &[("X-API-Key", key), ("Accept", "application/json")],
        body: Some(body),
    }) {
        Ok(v) => v,
        Err(e) if e.contains("has nothing there") => return Ok(None),
        Err(e) => return Err(e),
    };
    let marks = v["chapters"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| {
            let start = num(&c["start_ms"])? / 1000.0;
            let end = num(&c["end_ms"]).map(|e| e / 1000.0);
            let segment = match c["kind"].as_str().unwrap_or("chapter") {
                "intro" | "opening" | "op" => "intro",
                "credits" | "outro" | "ending" | "ed" => "credits",
                "recap" => "recap",
                "preview" => "preview",
                "post_credits" | "postcredits" => "postcredits",
                _ => "",
            };
            Some(Mark {
                start,
                end,
                title: c["name"].as_str().unwrap_or("").to_owned(),
                segment: segment.into(),
                ..Mark::default()
            })
        })
        .collect();
    let (fit, note) = match v["match"].as_str() {
        Some("exact") => (Fit::Exact, ""),
        Some("pal") => (Fit::Runtime, "Times changed for PAL speed"),
        _ => (Fit::Runtime, ""),
    };
    Ok(Set {
        source: "ChapterDB".into(),
        license: "ChapterDB database terms".into(),
        link: "https://chapterdb.net/".into(),
        fit,
        note: note.into(),
        marks,
        ..Set::default()
    }
    .tidy(Some(length)))
}

fn theintrodb(info: &Info, found: Option<&Found>, length: f64) -> Result<Option<Set>, String> {
    let who = match (id(info, found, "tmdb"), id(info, found, "imdb")) {
        (Some(t), _) => format!("tmdb_id={}", enc(t)),
        (_, Some(i)) => format!("imdb_id={}", enc(i)),
        _ => return Ok(None),
    };
    let ep = if info.kind.is_series() {
        let (Some(s), Some(e)) = (info.season, info.episode()) else { return Ok(None) };
        format!("&season={s}&episode={e}")
    } else {
        String::new()
    };
    let v = match net::json(&format!("https://api.theintrodb.org/v3/media?{who}{ep}"), &[]) {
        Ok(v) => v,
        Err(e) if e.contains("has nothing there") => return Ok(None),
        Err(e) => return Err(e),
    };
    let marks = [("intro", "intro"), ("recap", "recap"), ("credits", "credits"), ("preview", "preview")]
        .into_iter()
        .flat_map(|(k, w)| {
            v[k].as_array().into_iter().flatten().filter_map(move |x| seg(x, w, 0.001)).collect::<Vec<_>>()
        })
        .collect();
    Ok(Set { source: "TheIntroDB".into(), link: "https://theintrodb.org/".into(), marks, ..Set::default() }
        .tidy(Some(length)))
}

fn introdb(info: &Info, found: Option<&Found>, length: f64) -> Result<Option<Set>, String> {
    let Some(i) = id(info, found, "imdb") else { return Ok(None) };
    let series = info.kind.is_series();
    let tail = if series {
        let (Some(s), Some(e)) = (info.season, info.episode()) else { return Ok(None) };
        format!("&season={s}&episode={e}")
    } else {
        "&is_movie=true".into()
    };
    let v = match net::json(&format!("https://api.introdb.app/segments?imdb_id={}{tail}", enc(i)), &[]) {
        Ok(v) => v,
        Err(e) if e.contains("has nothing there") => return Ok(None),
        Err(e) => return Err(e),
    };
    let marks = [("intro", "intro"), ("recap", "recap"), ("outro", "credits"), ("post_credits", "postcredits")]
        .into_iter()
        .filter_map(|(k, w)| seg(&v[k], w, 0.001))
        // A beginning in the second half was entered wrong.
        .filter(|m| !(matches!(m.segment.as_str(), "intro" | "recap") && m.start > length / 2.0))
        .collect();
    Ok(Set {
        source: "IntroDB".into(),
        license: "ODbL-1.0".into(),
        link: "https://introdb.app/".into(),
        marks,
        ..Set::default()
    }
    .tidy(Some(length)))
}

fn aniskip(info: &Info, length: f64) -> Result<Option<Set>, String> {
    let Some(ep) = info.absolute.or(info.episode()) else { return Ok(None) };
    // Each season has an id of its own there.
    let title = match info.season {
        Some(s) if s > 1 && info.absolute.is_none() => format!("{} Season {s}", info.title),
        _ => info.title.clone(),
    };
    let ask = json!({"query": "query($q:String){Page(perPage:5){media(search:$q,type:ANIME){idMal title{romaji english native}}}}", "variables": {"q": title}});
    let v = net::ask_json(&Ask { url: "https://graphql.anilist.co", headers: &[], body: Some(ask) })?;
    let mal = v["data"]["Page"]["media"].as_array().into_iter().flatten().find_map(|m| {
        let fits = ["romaji", "english", "native"]
            .iter()
            .any(|k| crate::text::alike(m["title"][k].as_str().unwrap_or(""), &title) > 0.85);
        m["idMal"].as_u64().filter(|_| fits)
    });
    let Some(mal) = mal else { return Ok(None) };
    let v = match net::json(
        &format!(
            "https://api.aniskip.com/v2/skip-times/{mal}/{ep}?types=op&types=ed&types=recap&types=mixed-op&types=mixed-ed&episodeLength={length:.3}"
        ),
        &[],
    ) {
        Ok(v) => v,
        Err(e) if e.contains("has nothing there") => return Ok(None),
        Err(e) => return Err(e),
    };
    let mut near = true;
    let marks = v["results"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let theirs = num(&r["episodeLength"]).unwrap_or(length);
            // Another broadcast is cut in another way.
            if (theirs - length).abs() > 20.0 {
                return None;
            }
            near &= (theirs - length).abs() < 2.0;
            let word = match r["skipType"].as_str()? {
                "op" | "mixed-op" => "intro",
                "ed" | "mixed-ed" => "credits",
                "recap" => "recap",
                _ => return None,
            };
            Some(Mark {
                start: num(&r["interval"]["startTime"])?,
                end: num(&r["interval"]["endTime"]),
                segment: word.into(),
                ..Mark::default()
            })
        })
        .collect();
    Ok(Set {
        source: "AniSkip".into(),
        link: "https://api.aniskip.com/".into(),
        fit: if near { Fit::Runtime } else { Fit::Title },
        marks,
        ..Set::default()
    }
    .tidy(Some(length)))
}

fn sponsorblock(info: &Info, length: f64) -> Result<Option<Set>, String> {
    if info.video_id.is_empty() {
        return Ok(None);
    }
    let url = format!(
        "https://sponsor.ajay.app/api/skipSegments?videoID={}&categories={}&actionTypes={}",
        enc(&info.video_id),
        enc(r#"["sponsor","selfpromo","intro","outro","preview","music_offtopic","chapter"]"#),
        enc(r#"["skip","chapter"]"#)
    );
    let v = match net::json(&url, &[]) {
        Ok(v) => v,
        Err(e) if e.contains("has nothing there") => return Ok(None),
        Err(e) => return Err(e),
    };
    let marks = v
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            // The upload may have been cut again since.
            if num(&r["videoDuration"]).is_some_and(|d| d > 0.0 && (d - length).abs() > 3.0) {
                return None;
            }
            let (word, title) = match r["category"].as_str()? {
                "chapter" => ("", r["description"].as_str().unwrap_or("")),
                "sponsor" | "selfpromo" => ("sponsor", ""),
                "intro" => ("intro", ""),
                "outro" => ("credits", ""),
                "preview" => ("recap", ""),
                "music_offtopic" => ("custom", "Not music"),
                _ => return None,
            };
            Some(Mark {
                start: num(&r["segment"][0])?,
                end: num(&r["segment"][1]),
                title: title.into(),
                segment: word.into(),
                ..Mark::default()
            })
        })
        .collect();
    Ok(Set {
        source: "SponsorBlock".into(),
        license: "CC-BY-NC-SA-4.0".into(),
        link: "https://sponsor.ajay.app/".into(),
        fit: Fit::Runtime,
        marks,
        ..Set::default()
    }
    .tidy(Some(length)))
}

/// The names printed on a disc, for a video that has its chapters but not their names. They have no times, so they are
/// only used when the count is the same.
fn thediscdb(info: &Info, own: &[Mark], length: f64) -> Result<Option<Set>, String> {
    if own.len() < 3 || !own.iter().all(|m| is_plain(&m.title)) {
        return Ok(None);
    }
    let body = json!({"query": "query($t:String!){mediaItems(first:5,where:{title:{eq:$t}}){nodes{title year releases{title discs{titles{duration item{title season episode chapters{index title}}}}}}}}", "variables": {"t": info.title}});
    let v = net::ask_json(&Ask { url: "https://thediscdb.com/graphql", headers: &[], body: Some(body) })?;
    for m in v["data"]["mediaItems"]["nodes"].as_array().into_iter().flatten() {
        if info.year.is_some() && !info.kind.is_series() && m["year"].as_i64() != info.year.map(i64::from) {
            continue;
        }
        for r in m["releases"].as_array().into_iter().flatten() {
            for t in
                r["discs"].as_array().into_iter().flatten().flat_map(|d| d["titles"].as_array().into_iter().flatten())
            {
                let mut names: Vec<(i64, &str)> = t["item"]["chapters"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|c| Some((c["index"].as_i64()?, c["title"].as_str()?)))
                    .collect();
                names.sort_unstable();
                let same_length = t["duration"].as_str().and_then(clock).is_some_and(|d| (d - length).abs() < 3.0);
                // A last chapter that only holds the end has no name on many discs.
                if same_length && names.len() >= 3 && (own.len() == names.len() || own.len() == names.len() + 1) {
                    let marks = own
                        .iter()
                        .enumerate()
                        .map(|(i, m)| Mark { title: names.get(i).map_or("End", |n| n.1).to_owned(), ..m.clone() })
                        .collect();
                    return Ok(Some(Set {
                        source: "TheDiscDb".into(),
                        license: "MIT".into(),
                        link: "https://thediscdb.com/".into(),
                        fit: Fit::Runtime,
                        note: format!("Names from {}", r["title"].as_str().unwrap_or("the disc")),
                        marks,
                        odd: Vec::new(),
                    }));
                }
            }
        }
    }
    Ok(None)
}

/// Asks every source that has this sort of video. Gives the lists, the best fit first, and what couldn't be asked.
pub fn online(
    st: &Settings,
    video: &Path,
    info: &Info,
    found: Option<&Found>,
    probe: &Value,
) -> (Vec<Set>, Vec<String>) {
    let Some(length) = num(&probe["format"]["duration"]).filter(|l| *l > 1.0) else {
        return (Vec::new(), vec!["The video's length couldn't be read".into()]);
    };
    let (mut out, mut problems) = (Vec::new(), Vec::new());
    let mut take = |r: Result<Option<Set>, String>| match r {
        Ok(s) => out.extend(s),
        Err(e) => problems.push(e),
    };
    if info.kind == Kind::Creator {
        take(sponsorblock(info, length));
    } else {
        if st.chapterdb_key.trim().is_empty() {
            take(Err("ChapterDB wasn't asked: it needs a free key, entered in Preferences".into()));
        } else {
            take(chapterdb(st, video, info, found, length));
        }
        take(theintrodb(info, found, length));
        take(introdb(info, found, length));
        if info.kind == Kind::Anime {
            take(aniskip(info, length));
        }
        take(thediscdb(info, &embedded(probe), length));
    }
    out.sort_by_key(|s| match s.fit {
        Fit::Exact => 0,
        Fit::Runtime => 1,
        Fit::Title => 2,
    });
    (out, problems)
}

/// One list from several: the first that has names gives the chapters, and the first that has a sort of part gives that.
pub fn merge(sets: &[Set]) -> Vec<(usize, Mark)> {
    let mut out: Vec<(usize, Mark)> = Vec::new();
    let named = |s: &Set| s.marks.iter().any(|m| m.segment.is_empty() && !is_plain(&m.title));
    if let Some((i, s)) = sets
        .iter()
        .enumerate()
        .find(|(_, s)| named(s))
        .or_else(|| sets.iter().enumerate().find(|(_, s)| s.chapters() > 0))
    {
        out.extend(s.marks.iter().filter(|m| m.segment.is_empty()).map(|m| (i, m.clone())));
    }
    for (i, s) in sets.iter().enumerate() {
        for m in s.marks.iter().filter(|m| !m.segment.is_empty()) {
            if !out.iter().any(|(j, o)| *j != i && o.segment == m.segment) {
                out.push((i, m.clone()));
            }
        }
    }
    out.sort_by(|a, b| a.1.start.total_cmp(&b.1.start));
    out
}

/// Saves chapters and parts in the video's `.wittyinfo`. Those a person or another program put there stay, unless
/// `replace`.
pub fn save_witty(video: &Path, sets: &[Set], replace: bool) -> Result<PathBuf, String> {
    let path = video.with_extension("wittyinfo");
    let mut p = match crate::metadata::read_there(&path, witty_format::limits::MAX_FILE) {
        Ok(b) => Package::load(&b).map_err(|e| format!("{} was left alone: {e}", path.display()))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Package::new(&WITTYINFO),
        Err(e) => return Err(e.to_string()),
    };
    let marks = merge(sets);
    if marks.is_empty() {
        return Err("There is nothing to save".into());
    }
    let cut = p.doc.get("/cuts/0").is_none().then(|| crate::metadata::cut_of(video)).flatten();
    p.change(|m| {
        if !m.contains_key("scope") {
            m.insert("scope".into(), "item".into());
        }
        if let Some(c) = cut {
            m.insert("cuts".into(), json!([c]));
        }
        // The sources, so each entry can say who it is from.
        let mut ids: Vec<String> = Vec::new();
        if let Some(list) = m
            .entry("record")
            .or_insert_with(|| json!({}))
            .as_object_mut()
            .and_then(|r| r.entry("sources").or_insert_with(|| json!([])).as_array_mut())
        {
            for s in sets {
                let name = if s.link.is_empty() { "A chapter file or the video itself" } else { &s.source };
                let known = list.iter().find(|x| x["label"] == name).and_then(|x| x["id"].as_str().map(str::to_owned));
                ids.push(known.unwrap_or_else(|| {
                    let id = (1..)
                        .map(|n| format!("source{n}"))
                        .find(|id| !list.iter().any(|x| x["id"] == id.as_str()))
                        .expect("endless");
                    let mut o =
                        json!({"id": id, "kind": if s.link.is_empty() { "file" } else { "service" }, "label": name});
                    if !s.link.is_empty() {
                        o["link"] = json!({"label": name, "url": s.link});
                    }
                    if !s.license.is_empty() {
                        o["license"] = s.license.clone().into();
                    }
                    list.push(o);
                    id
                }));
            }
        }
        let origin = |i: usize, mk: &Mark| {
            let mut o = json!({"how": "program", "source": ids.get(i)});
            if let Some(c) = mk.certainty {
                o["certainty"] = c.clamp(0.0, 1.0).into();
            }
            o
        };
        let time = |t: f64| Value::from((t * 1000.0).round() / 1000.0);
        let (mut chapters, mut segments) = (Vec::new(), Vec::new());
        for (i, mk) in &marks {
            let mut o = Map::new();
            let is_part = !mk.segment.is_empty();
            let n = if is_part { segments.len() } else { chapters.len() } + 1;
            o.insert("id".into(), format!("{}{n}", if is_part { "wmr-segment" } else { "wmr-chapter" }).into());
            o.insert("start".into(), time(mk.start));
            if let Some(e) = mk.end {
                o.insert("end".into(), time(e));
            }
            let title: String = mk.title.chars().filter(|c| !c.is_control()).take(200).collect();
            if is_part {
                o.insert("type".into(), mk.segment.clone().into());
                if !title.is_empty() {
                    o.insert("label".into(), title.into());
                }
            } else {
                o.insert(
                    "title".into(),
                    if title.trim().is_empty() { format!("Chapter {n}").into() } else { title.into() },
                );
            }
            o.insert("origin".into(), origin(*i, mk));
            if is_part { segments.push(Value::Object(o)) } else { chapters.push(Value::Object(o)) }
        }
        for (key, new) in [("chapters", chapters), ("segments", segments)] {
            let ours = m
                .get(key)
                .and_then(Value::as_array)
                .is_none_or(|a| a.iter().all(|x| x["id"].as_str().is_some_and(|i| i.starts_with("wmr-"))));
            if !new.is_empty() && (replace || ours) {
                m.insert(key.into(), new.into());
            }
        }
    })
    .map_err(|e| e.to_string())?;
    p.stamp("", "WittyMediaRenamer", env!("CARGO_PKG_VERSION"), &jiff::Timestamp::now().to_string())
        .map_err(|e| e.to_string())?;
    let b = p.to_bytes().map_err(|e| e.to_string())?;
    crate::settings::write_whole(&path, &b, false).map_err(|e| e.to_string())?;
    Ok(path)
}

/// FFmpeg's metadata text for a list of chapters.
pub fn ffmetadata(marks: &[Mark], length: f64) -> String {
    let esc = |s: &str| {
        s.chars()
            .filter(|c| !c.is_control())
            .flat_map(|c| if "=;#\\".contains(c) { vec!['\\', c] } else { vec![c] })
            .collect::<String>()
    };
    let ch: Vec<&Mark> = marks.iter().filter(|m| m.segment.is_empty()).collect();
    let mut o = String::from(";FFMETADATA1\n");
    for (i, m) in ch.iter().enumerate() {
        let end = ch.get(i + 1).map_or(length, |n| n.start).max(m.start);
        o += &format!(
            "[CHAPTER]\nTIMEBASE=1/1000\nSTART={}\nEND={}\ntitle={}\n",
            (m.start * 1000.0) as u64,
            (end * 1000.0) as u64,
            esc(&m.title)
        );
    }
    o
}

/// Puts chapters into the video file itself. Picture and sound are copied as they are. The new file is checked before it
/// takes the old one's place.
pub fn embed(video: &Path, sets: &[Set]) -> Result<(), String> {
    let ff = crate::tools::find("ffmpeg").ok_or("FFmpeg wasn't found")?;
    let ext = ext_of(&video.to_string_lossy());
    if !matches!(ext.as_str(), "mkv" | "mp4" | "m4v" | "mov" | "mka" | "webm" | "m4b") {
        return Err(format!("A .{ext} file can't hold chapters. MKV and MP4 can"));
    }
    let before = crate::probe::ffprobe(video).ok_or("ffprobe couldn't read this file")?;
    let length = num(&before["format"]["duration"]).unwrap_or(0.0);
    let marks: Vec<Mark> = merge(sets).into_iter().map(|(_, m)| m).filter(|m| m.segment.is_empty()).collect();
    if marks.is_empty() {
        return Err("There are no chapters to put in, only parts to skip".into());
    }
    let name = video.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let tmp = video.with_file_name(format!(".wmr-{}-chapters-{name}", std::process::id()));
    let near = crate::near::Near::new(tmp)?;
    let tmp = near.path.clone();
    let meta = tmp.with_extension("ffmeta");
    // Made new, so that a link someone put there under this name isn't written through.
    let _ = std::fs::remove_file(&meta);
    std::fs::File::create_new(&meta)
        .and_then(|mut f| std::io::Write::write_all(&mut f, ffmetadata(&marks, length).as_bytes()))
        .map_err(|e| e.to_string())?;
    let mut c = crate::tools::command(&ff);
    c.args(["-v", "error", "-nostdin", "-n"])
        .args(crate::tools::input_guard(video))
        .arg("-i")
        .arg(crate::tools::arg_path(video))
        .args(["-protocol_whitelist", "file", "-f", "ffmetadata", "-i"])
        .arg(crate::tools::arg_path(&meta));
    c.args(["-map", "0", "-map_metadata", "0", "-map_chapters", "1", "-c", "copy"]);
    if matches!(ext.as_str(), "mp4" | "m4v" | "mov" | "m4b") {
        // The old chapter track goes: FFmpeg writes a new one.
        c.args(["-map", "-0:d", "-movflags", "+faststart"]);
    }
    let run = crate::tools::run(c.arg(crate::tools::arg_path(&tmp)), std::time::Duration::from_secs(6 * 3600), 1 << 20);
    let _ = disk::remove_file(&meta);
    let check = || -> Result<(), String> {
        let r = run.map_err(|e| e.to_string())?;
        if !r.status.success() {
            return Err(crate::tools::last_line(&r.stderr));
        }
        let after = crate::probe::ffprobe(&tmp).ok_or("The new file couldn't be read")?;
        let count =
            |v: &Value| v["streams"].as_array().into_iter().flatten().filter(|s| s["codec_type"] != "data").count();
        let same =
            (num(&after["format"]["duration"]).unwrap_or(0.0) - length).abs() < 1.0 && count(&after) == count(&before);
        if !same || embedded(&after).len() != marks.len() {
            return Err("The new file wasn't the same as the old one, so nothing was changed".into());
        }
        let new = near.bring(&std::sync::atomic::AtomicBool::new(false), &mut |_| {})?;
        // The old file waits under another name until the new one is in its place.
        let old = video.with_file_name(format!(".wmr-{}-old-{name}", std::process::id()));
        disk::rename(video, &old).map_err(|e| e.to_string())?;
        if let Err(e) = disk::rename(new, video) {
            let _ = disk::rename(&old, video);
            return Err(e.to_string());
        }
        let _ = disk::remove_file(&old);
        Ok(())
    };
    check()
}
