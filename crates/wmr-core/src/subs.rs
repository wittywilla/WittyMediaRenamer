//! Subtitles: found online, taken out of the video, or paired with files that lie beside it under another name.

use crate::disk;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::lang;
use crate::model::Info;
use crate::net::{self, Ask, enc};
use crate::settings::Settings;
use crate::text::ext_of;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sub {
    pub id: String,
    /// Two letters.
    pub language: String,
    pub release: String,
    pub downloads: u64,
    /// Made for exactly this file.
    pub exact: bool,
    pub hearing_impaired: bool,
    pub forced: bool,
    /// A program wrote it.
    pub machine: bool,
    url: String,
    pub format: String,
    pub score: f64,
}

/// OpenSubtitles' own checksum: the size, and the first and last 64 KB as numbers.
pub fn movie_hash(path: &Path) -> Option<(u64, u64)> {
    use std::io::{Seek, SeekFrom};
    let mut f = disk::File::open(path).ok()?;
    let size = f.metadata().ok()?.len();
    if size < 131_072 {
        return None;
    }
    let mut sum = size;
    let mut b = vec![0u8; 65_536];
    for at in [SeekFrom::Start(0), SeekFrom::End(-65_536)] {
        f.seek(at).ok()?;
        f.read_exact(&mut b).ok()?;
        for c in b.as_chunks().0 {
            sum = sum.wrapping_add(u64::from_le_bytes(*c));
        }
    }
    Some((sum, size))
}

fn s(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

/// More than anyone looks through.
const MOST_FOUND: usize = 1000;

/// A language's two letters, or nothing. No code or name of one is long.
fn language(v: &Value) -> String {
    let l = v.as_str().filter(|l| l.len() <= 60).and_then(lang::code);
    l.unwrap_or("").to_owned()
}

/// Searches with a person's own key, or without one at the older address.
pub fn search(st: &Settings, path: &Path, info: &Info, langs: &[String]) -> Result<Vec<Sub>, String> {
    let hash = movie_hash(path);
    let mut out = if st.opensubtitles_key.trim().is_empty() {
        search_open(hash, info, langs)?
    } else {
        search_key(st, hash, info, langs)?
    };
    let name = path.file_stem().unwrap_or_default().to_string_lossy().to_lowercase();
    for x in &mut out {
        let r = x.release.to_lowercase();
        let has = |v: &str| !v.is_empty() && r.contains(&v.to_lowercase());
        // The same release is timed the same.
        x.score = f64::from(u8::from(x.exact)) * 100.0
            + if r == name { 60.0 } else { 0.0 }
            + if has(&info.group) { 25.0 } else { 0.0 }
            + if has(&info.source) || info.source == "WEB-DL" && r.contains("web") { 12.0 } else { 0.0 }
            + if has(&info.resolution) { 4.0 } else { 0.0 }
            + (x.downloads as f64 + 1.0).log10() * 2.0
            - if x.machine { 40.0 } else { 0.0 }
            - if x.hearing_impaired == st.hearing_impaired { 0.0 } else { 6.0 }
            - if x.forced { 30.0 } else { 0.0 };
    }
    out.sort_by(|a, b| b.score.total_cmp(&a.score));
    Ok(out)
}

fn imdb(info: &Info) -> Option<String> {
    info.ids
        .get("imdb")
        .map(|i| i.trim_start_matches("tt").trim_start_matches('0').to_owned())
        .filter(|i| !i.is_empty() && i.chars().all(|c| c.is_ascii_digit()))
}

fn search_open(hash: Option<(u64, u64)>, info: &Info, langs: &[String]) -> Result<Vec<Sub>, String> {
    let codes: Vec<&str> = langs.iter().map(|l| if l == "pt" { "por,pob" } else { lang::three(l) }).collect();
    let tail = format!("/sublanguageid-{}", codes.join(","));
    let ep = if info.kind.is_series() {
        match (info.episode(), info.season) {
            (Some(e), Some(s)) => format!("/episode-{e}/{{}}/season-{s}"),
            _ => return Err("The season and episode aren't known yet".into()),
        }
    } else {
        "/{}".into()
    };
    let base = "https://rest.opensubtitles.org/search";
    let mut urls = Vec::new();
    if let Some((h, size)) = hash {
        urls.push((format!("{base}/moviebytesize-{size}/moviehash-{h:016x}{tail}"), true));
    }
    if let Some(i) = imdb(info) {
        urls.push((format!("{base}{}{tail}", ep.replace("{}", &format!("imdbid-{i}"))), false));
    } else if !info.title.is_empty() {
        let mut q = info.title.to_lowercase();
        if let (false, Some(y)) = (info.kind.is_series(), info.year) {
            q += &format!(" {y}");
        }
        urls.push((format!("{base}{}{tail}", ep.replace("{}", &format!("query-{}", enc(&q)))), false));
    }
    let mut out: Vec<Sub> = Vec::new();
    let mut problem = None;
    for (url, exact) in urls {
        let v = match net::json(&url, &[]) {
            Ok(v) => v,
            Err(e) => {
                problem = Some(e);
                continue;
            }
        };
        for r in v.as_array().into_iter().flatten().take(MOST_FOUND) {
            let x = Sub {
                id: s(&r["IDSubtitleFile"]),
                language: language(&r["SubLanguageID"]),
                release: s(&r["MovieReleaseName"]).trim().to_owned(),
                downloads: s(&r["SubDownloadsCnt"]).parse().unwrap_or(0),
                exact,
                hearing_impaired: s(&r["SubHearingImpaired"]) == "1",
                forced: s(&r["SubForeignPartsOnly"]) == "1",
                machine: s(&r["SubAutoTranslation"]) == "1",
                url: s(&r["SubDownloadLink"]),
                format: s(&r["SubFormat"]),
                ..Sub::default()
            };
            // A subtitle in two parts is for a video in two parts.
            if s(&r["SubSumCD"]) == "1" && !x.url.is_empty() && !out.iter().any(|o| o.id == x.id) {
                out.push(x);
            }
        }
    }
    match problem {
        Some(e) if out.is_empty() => Err(e),
        _ => Ok(out),
    }
}

const API: &str = "https://api.opensubtitles.com/api/v1";

fn search_key(st: &Settings, hash: Option<(u64, u64)>, info: &Info, langs: &[String]) -> Result<Vec<Sub>, String> {
    let mut codes: Vec<String> = langs
        .iter()
        .flat_map(|l| {
            if l == "pt" {
                vec!["pt-br".into(), "pt-pt".into()]
            } else if l == "zh" {
                vec!["zh-cn".into(), "zh-tw".into()]
            } else {
                vec![l.clone()]
            }
        })
        .collect();
    codes.sort();
    let series = info.kind.is_series();
    // Their address wants its parts in order of name.
    let mut q: Vec<(&str, String)> = vec![("languages", codes.join(","))];
    if let Some((h, _)) = hash {
        q.push(("moviehash", format!("{h:016x}")));
    }
    if series {
        q.push(("episode_number", info.episode().ok_or("The episode isn't known yet")?.to_string()));
        q.push(("season_number", info.season.ok_or("The season isn't known yet")?.to_string()));
    }
    match imdb(info) {
        Some(i) => q.push((if series { "parent_imdb_id" } else { "imdb_id" }, i)),
        None => {
            q.push(("query", info.title.to_lowercase()));
            if let (false, Some(y)) = (series, info.year) {
                q.push(("year", y.to_string()));
            }
        }
    }
    q.sort();
    let url =
        format!("{API}/subtitles?{}", q.iter().map(|(k, v)| format!("{k}={}", enc(v))).collect::<Vec<_>>().join("&"));
    let v = net::json(&url, &[("Api-Key", st.opensubtitles_key.trim()), ("Accept", "application/json")])?;
    Ok(v["data"]
        .as_array()
        .into_iter()
        .flatten()
        .take(MOST_FOUND)
        .filter_map(|r| {
            let a = &r["attributes"];
            Some(Sub {
                id: s(&a["files"].as_array()?.first()?["file_id"]),
                language: language(&a["language"]),
                release: s(&a["release"]),
                downloads: a["download_count"].as_u64().unwrap_or(0),
                exact: a["moviehash_match"] == true,
                hearing_impaired: a["hearing_impaired"] == true,
                forced: a["foreign_parts_only"] == true,
                machine: a["machine_translated"] == true || a["ai_translated"] == true,
                format: "srt".into(),
                ..Sub::default()
            })
        })
        .collect())
}

/// Signs in for the larger daily number of downloads. Only the token is kept.
pub fn sign_in(key: &str, user: &str, password: &str) -> Result<String, String> {
    let b = net::fetch(
        &Ask {
            url: &format!("{API}/login"),
            headers: &[("Api-Key", key.trim()), ("Accept", "application/json")],
            body: Some(json!({"username": user, "password": password})),
        },
        1 << 20,
    )?;
    let v: Value = serde_json::from_slice(&b).map_err(|e| e.to_string())?;
    Some(s(&v["token"]))
        .filter(|t| !t.is_empty())
        .ok_or_else(|| "OpenSubtitles didn't accept that name and password".into())
}

/// The largest subtitle taken, unpacked.
const MOST: u64 = 16 << 20;

/// Gets a subtitle's text, as UTF-8.
pub fn download(st: &Settings, x: &Sub) -> Result<Vec<u8>, String> {
    let raw = if x.url.is_empty() {
        let bearer = format!("Bearer {}", st.opensubtitles_token);
        let mut h = vec![("Api-Key", st.opensubtitles_key.trim()), ("Accept", "application/json")];
        if !st.opensubtitles_token.is_empty() {
            h.push(("Authorization", &bearer));
        }
        let id: u64 = x.id.parse().map_err(|_| "This subtitle has no number")?;
        let b = net::fetch(
            &Ask { url: &format!("{API}/download"), headers: &h, body: Some(json!({"file_id": id})) },
            1 << 20,
        )?;
        let v: Value = serde_json::from_slice(&b).map_err(|_| "OpenSubtitles gave an answer that can't be read")?;
        net::fetch(&Ask { url: &s(&v["link"]), headers: &[], body: None }, 8 << 20)?
    } else {
        net::fetch(&Ask { url: &x.url, headers: &[], body: None }, 8 << 20)?
    };
    let data = if raw.starts_with(&[0x1f, 0x8b]) {
        let mut out = Vec::new();
        flate2::read::GzDecoder::new(&raw[..]).take(MOST + 1).read_to_end(&mut out).map_err(|e| e.to_string())?;
        if out.len() as u64 > MOST {
            return Err("the subtitle is far too large".into());
        }
        out
    } else {
        raw
    };
    let text = to_utf8(&data);
    // An error page, or a spent day's "please pay" note, isn't a subtitle.
    crate::text::rx!(
        TIMED,
        r"(?m)\d\d:\d\d[.,]\d{1,3}[ \t]*-->[ \t]*\d|^\[Events\]|^\{\d+\}\{\d+\}|\A\s*WEBVTT|^\d\d:\d\d:\d\d[.:]\d\d"
    );
    let page = text
        .trim_start()
        .get(..9)
        .is_some_and(|t| t.eq_ignore_ascii_case("<!doctype") || t.to_ascii_lowercase().starts_with("<html"));
    let timed = !page && !text.contains('\0') && TIMED.is_match(&text);
    if timed { Ok(text.into_bytes()) } else { Err("what came back isn't a subtitle".into()) }
}

/// UTF-8 as it is, UTF-16 by its mark, and anything else as Western European, the usual one.
pub fn to_utf8(b: &[u8]) -> String {
    if let Some(r) = b.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(r).into_owned();
    }
    for (mark, big) in [([0xFF, 0xFE], false), ([0xFE, 0xFF], true)] {
        if let Some(r) = b.strip_prefix(&mark) {
            let u: Vec<u16> = r
                .as_chunks()
                .0
                .iter()
                .map(|c| if big { u16::from_be_bytes(*c) } else { u16::from_le_bytes(*c) })
                .collect();
            return String::from_utf16_lossy(&u);
        }
    }
    match std::str::from_utf8(b) {
        Ok(t) => t.to_owned(),
        Err(_) => {
            const HIGH: [char; 32] = [
                '€', ' ', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', ' ', 'Ž', ' ', ' ', '‘', '’', '“',
                '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', ' ', 'ž', 'Ÿ',
            ];
            b.iter()
                .map(|c| if (0x80..0xA0).contains(c) { HIGH[usize::from(c - 0x80)] } else { char::from(*c) })
                .collect()
        }
    }
}

/// Where a subtitle goes: `<video>.en.srt`, with `.forced` or `.sdh`.
pub fn path_for(video: &Path, x: &Sub) -> PathBuf {
    let ext = if matches!(x.format.as_str(), "srt" | "ass" | "ssa" | "vtt" | "sub") { &x.format } else { "srt" };
    let stem = video.file_stem().unwrap_or_default().to_string_lossy();
    let kind = if x.forced {
        ".forced"
    } else if x.hearing_impaired {
        ".sdh"
    } else {
        ""
    };
    // A language is a code, whoever says it.
    let code = |l: &&str| (1..=12).contains(&l.len()) && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    let language = Some(x.language.as_str()).filter(code).unwrap_or("und");
    video.with_file_name(format!("{stem}.{language}{kind}.{ext}"))
}

/// Languages a video has a subtitle for already, beside it.
pub fn have(video: &Path) -> Vec<String> {
    let stem = video.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let Some(dir) = video.parent() else { return Vec::new() };
    let mut v: Vec<String> = disk::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            let rest = n.strip_prefix(&stem)?;
            crate::detect::SUBTITLE.contains(&ext_of(&n).as_str()).then_some(())?;
            Some(rest.split('.').find_map(lang::code).unwrap_or("und").to_owned())
        })
        .collect();
    v.sort();
    v.dedup();
    v
}

/// A text subtitle track inside a video.
#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    pub index: u64,
    pub codec: String,
    pub language: String,
    pub title: String,
    pub forced: bool,
}

pub fn tracks(v: &Value) -> Vec<Track> {
    v["streams"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|s| s["codec_type"] == "subtitle")
        .map(|t| Track {
            index: t["index"].as_u64().unwrap_or(0),
            codec: s(&t["codec_name"]),
            language: lang::code(&s(&t["tags"]["language"])).unwrap_or("und").to_owned(),
            title: s(&t["tags"]["title"]),
            forced: t["disposition"]["forced"] == 1,
        })
        .collect()
}

/// Takes the text tracks out of a video into files beside it. Pictures from discs stay: they aren't text.
pub fn extract(video: &Path, langs: &[String]) -> Result<Vec<PathBuf>, String> {
    let ff = crate::tools::find("ffmpeg").ok_or("FFmpeg wasn't found")?;
    let all = tracks(&crate::probe::ffprobe(video).ok_or("ffprobe couldn't read this file")?);
    let mut out = Vec::new();
    for t in all.iter().filter(|t| langs.is_empty() || langs.contains(&t.language) || t.language == "und") {
        let ext = match t.codec.as_str() {
            "ass" | "ssa" => "ass",
            "subrip" | "mov_text" | "text" | "webvtt" => "srt",
            _ => continue,
        };
        let x = Sub {
            language: t.language.clone(),
            forced: t.forced,
            hearing_impaired: t.title.to_lowercase().contains("sdh"),
            format: ext.into(),
            ..Sub::default()
        };
        let to = path_for(video, &x);
        if disk::exists(&to) {
            continue;
        }
        let mut c = crate::tools::command(&ff);
        c.args(["-v", "error", "-nostdin", "-n"])
            .args(crate::tools::input_guard(video))
            .arg("-i")
            .arg(crate::tools::arg_path(video))
            .args(["-map", &format!("0:{}", t.index)])
            .arg(crate::tools::arg_path(&to));
        // The whole video is read for it, and that can be over a slow network.
        let r =
            crate::tools::run(&mut c, std::time::Duration::from_secs(2 * 3600), 1 << 20).map_err(|e| e.to_string())?;
        if r.status.success() {
            out.push(to);
        } else {
            let _ = disk::remove_file(&to);
            return Err(crate::tools::last_line(&r.stderr));
        }
    }
    Ok(out)
}

/// Pairs loose subtitles with a video: those in its folder or a `Subs` folder that name the same episode, or any when
/// it is the only video there. Gives each with the name it should have.
pub fn pair(video: &Path, info: &Info, only_video: bool) -> Vec<(PathBuf, PathBuf)> {
    let Some(dir) = video.parent() else { return Vec::new() };
    let stem = video.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let mut dirs = vec![dir.to_path_buf()];
    for sub in ["Subs", "subs", "Subtitles", "subtitles", "Sub"] {
        let d = dir.join(sub);
        if disk::is_dir(&d) && !dirs.iter().any(|x| disk::canonicalize(x).ok() == disk::canonicalize(&d).ok()) {
            dirs.push(d.join(&stem));
            dirs.push(d);
        }
    }
    let mut out: Vec<(PathBuf, PathBuf)> = Vec::new();
    for d in dirs {
        let mut files: Vec<PathBuf> =
            disk::read_dir(&d).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| disk::is_file(p)).collect();
        files.sort();
        for p in files {
            let n = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let ext = ext_of(&n);
            if !crate::detect::SUBTITLE.contains(&ext.as_str()) || n.starts_with(&stem) && d == dir {
                continue;
            }
            let own = d.ends_with(&stem);
            let sub = crate::detect::detect(&p.with_extension("mkv"), None);
            let same_ep = info.kind.is_series()
                && sub.season.is_some()
                && sub.season == info.season
                && sub.episodes == info.episodes
                && !sub.episodes.is_empty();
            if !(own || same_ep || only_video && !info.kind.is_series()) {
                continue;
            }
            let low = n.to_lowercase();
            let lang =
                low.split(['.', '_', '-', ' ', '(', ')', '[', ']']).rev().skip(1).find_map(lang::code).unwrap_or("und");
            let x = Sub {
                language: lang.into(),
                forced: low.contains("forced"),
                hearing_impaired: low.contains("sdh") || low.contains("hearing"),
                format: ext.clone(),
                ..Sub::default()
            };
            let mut to = path_for(video, &x);
            let mut k = 2;
            while disk::exists(&to) || out.iter().any(|(_, t)| *t == to) {
                to = path_for(video, &x).with_extension(format!("{k}.{ext}"));
                k += 1;
            }
            out.push((p, to));
        }
    }
    out
}
