//! Subtitles: found online, taken out of the video, or paired with files that lie beside it under another name.

use crate::disk;
use crate::metadata::Mode;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::lang;
use crate::model::Info;
use crate::net::{self, Ask, enc};
use crate::settings::Settings;
use crate::submatch::{self, Look, Timing, Type, retimed};
use crate::text::ext_of;

/// Who has a subtitle.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Source {
    #[default]
    OpenSubtitles,
    Subvault,
    SubDl,
    SubSource,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Source::OpenSubtitles => "OpenSubtitles",
            Source::Subvault => "Subvault",
            Source::SubDl => "SubDL",
            Source::SubSource => "SubSource",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sub {
    pub source: Source,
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
    /// The season and episode wanted out of an archive that may hold more.
    episode: Option<(u32, u32)>,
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
    // Brazil's Portuguese, as SubDL writes it: "br" alone is Breton.
    let l = v
        .as_str()
        .filter(|l| l.len() <= 60)
        .and_then(|l| if l.eq_ignore_ascii_case("br_pt") { Some("pt") } else { lang::code(l) });
    l.unwrap_or("").to_owned()
}

type Found = Result<Vec<Sub>, String>;

/// Asks every service that can be asked, at the same time. One that fails doesn't stop the others.
pub fn search(st: &Settings, path: &Path, info: &Info, langs: &[String]) -> Found {
    let hash = movie_hash(path);
    let has = |k: &str| !k.trim().is_empty();
    let mut asked: Vec<(Source, Box<dyn Fn() -> Found + Send + Sync + '_>)> = vec![(
        Source::OpenSubtitles,
        if has(&st.opensubtitles_key) {
            Box::new(move || search_key(st, hash, info, langs))
        } else {
            Box::new(move || search_open(hash, info, langs))
        },
    )];
    if info.kind.is_series() {
        asked.push((Source::Subvault, Box::new(move || search_subvault(info, langs))));
    }
    if has(&st.subdl_key) {
        asked.push((Source::SubDl, Box::new(move || search_subdl(st, info, langs))));
    }
    if has(&st.subsource_key) {
        asked.push((Source::SubSource, Box::new(move || search_subsource(st, info, langs))));
    }
    let answers: Vec<(Source, Found)> = std::thread::scope(|s| {
        let running: Vec<_> = asked.iter().map(|(who, ask)| (*who, s.spawn(ask))).collect();
        let end = |r: std::thread::Result<Found>| r.unwrap_or_else(|_| Err("The search stopped by itself".into()));
        running.into_iter().map(|(who, t)| (who, end(t.join()))).collect()
    });
    let mut out: Vec<Sub> = Vec::new();
    let mut problems = Vec::new();
    for (who, a) in answers {
        match a {
            Ok(v) => out.extend(v.into_iter().map(|x| Sub { source: who, ..x })),
            Err(e) => problems.push((who, e)),
        }
    }
    if out.is_empty() && !problems.is_empty() {
        let mut all: Vec<String> = problems.into_iter().map(|p| p.1).collect();
        all.dedup();
        return Err(all.join(". "));
    }
    for (who, e) in problems {
        crate::log::failure(&format!("{} couldn't be asked for subtitles", who.label()), &e);
    }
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
            // Few players read the older kinds.
            - if matches!(x.format.as_str(), "srt" | "ass" | "ssa" | "vtt") { 0.0 } else { 15.0 }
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

/// The season and episode, for a show.
fn numbers(info: &Info) -> Result<(u32, u32), String> {
    info.season.zip(info.episode()).ok_or_else(|| "The season and episode aren't known yet".into())
}

/// A title to compare: without its year, as some services write it.
fn plain(title: &str) -> String {
    crate::text::rx!(YEAR, r"\s*\(\d{4}(?:\s*-\s*\d{0,4})?\)\s*$");
    crate::text::key(&YEAR.replace(title, ""))
}

/// The one of several releases a subtitle is for that is this file's, or else the first.
fn release(all: &[String], info: &Info) -> String {
    let fits = |r: &&String| {
        let r = r.to_lowercase();
        !info.group.is_empty() && r.contains(&info.group.to_lowercase())
    };
    all.iter().find(fits).or(all.first()).cloned().unwrap_or_default()
}

fn texts(v: &Value) -> Vec<String> {
    let all = v.as_array().into_iter().flatten().take(100).map(|r| s(r).trim().to_owned());
    all.filter(|r| !r.is_empty()).collect()
}

const SUBVAULT: &str = "https://api.gestdown.info";

/// Shows only, and no key.
fn search_subvault(info: &Info, langs: &[String]) -> Found {
    let (season, episode) = numbers(info)?;
    let digits = |k: &str| info.ids.get(k).filter(|i| !i.is_empty() && i.bytes().all(|b| b.is_ascii_digit()));
    let shows = match digits("tvdb") {
        Some(i) => none_is_fine(net::json(&format!("{SUBVAULT}/shows/external/tvdb/{i}"), &[]))?,
        None => Value::Null,
    };
    let mut show = shows["shows"].as_array().and_then(|a| a.first()).map(|x| s(&x["id"]));
    if show.is_none() && !info.title.is_empty() {
        let v = none_is_fine(net::json(&format!("{SUBVAULT}/shows/search/{}", enc(&info.title)), &[]))?;
        let all: Vec<&Value> = v["shows"].as_array().into_iter().flatten().take(MOST_FOUND).collect();
        let named: Vec<&&Value> = all.iter().filter(|x| plain(&s(&x["name"])) == plain(&info.title)).collect();
        let of_year = |x: &&&&Value| info.year.is_some_and(|y| s(&x["name"]).contains(&format!("({y}")));
        let by_id = digits("tmdb").and_then(|i| all.iter().find(|x| s(&x["tmdbId"]) == *i));
        // Two shows of one name can't be told apart without a year.
        let only = || named.iter().find(of_year).or(named.first().filter(|_| named.len() == 1)).copied();
        show = by_id.or_else(only).map(|x| s(&x["id"]));
    }
    let Some(show) = show.filter(|i| !i.is_empty()) else { return Ok(Vec::new()) };
    let mut out: Vec<Sub> = Vec::new();
    for l in langs {
        let names =
            if l == "pt" { vec!["Portuguese".into(), "Portuguese (Brazilian)".into()] } else { vec![lang::name(l)] };
        for name in names {
            let url = format!("{SUBVAULT}/subtitles/get/{}/{season}/{episode}/{}", enc(&show), enc(&name));
            let v = none_is_fine(net::json(&url, &[]))?;
            for r in v["matchingSubtitles"].as_array().into_iter().flatten().take(MOST_FOUND) {
                let to = s(&r["downloadUri"]);
                let x = Sub {
                    id: s(&r["subtitleId"]),
                    language: l.clone(),
                    release: Some(s(&r["release"])).filter(|r| !r.is_empty()).unwrap_or_else(|| s(&r["version"])),
                    downloads: r["downloadCount"].as_u64().unwrap_or(0),
                    hearing_impaired: r["hearingImpaired"] == true,
                    url: if to.starts_with('/') { format!("{SUBVAULT}{to}") } else { to },
                    format: "srt".into(),
                    ..Sub::default()
                };
                // One that is still being translated has holes.
                if r["completed"] != false && !x.url.is_empty() && !out.iter().any(|o| o.id == x.id) {
                    out.push(x);
                }
            }
        }
    }
    Ok(out)
}

/// "Nothing there" is an answer, not a problem.
fn none_is_fine(r: Result<Value, String>) -> Result<Value, String> {
    match r {
        Err(e) if e.ends_with("has nothing there") => Ok(Value::Null),
        r => r,
    }
}

const SUBDL: &str = "https://api.subdl.com/api/v1/subtitles";

fn search_subdl(st: &Settings, info: &Info, langs: &[String]) -> Found {
    let series = info.kind.is_series();
    let episode = if series { Some(numbers(info)?) } else { None };
    let codes: Vec<String> =
        langs.iter().map(|l| if l == "pt" { "PT,BR_PT".into() } else { l.to_uppercase() }).collect();
    let mut q: Vec<(&str, String)> = vec![
        ("api_key", st.subdl_key.trim().to_owned()),
        ("type", if series { "tv" } else { "movie" }.into()),
        ("languages", codes.join(",")),
        ("subs_per_page", "30".into()),
        ("releases", "1".into()),
    ];
    if let Some((s, e)) = episode {
        q.push(("season_number", s.to_string()));
        q.push(("episode_number", e.to_string()));
    }
    if let Some(i) = imdb(info) {
        q.push(("imdb_id", format!("tt{i:0>7}")));
    } else if let Some(i) = info.ids.get("tmdb").filter(|i| !i.is_empty()) {
        q.push(("tmdb_id", i.clone()));
    } else {
        q.push(("film_name", info.title.clone()));
        if let (false, Some(y)) = (series, info.year) {
            q.push(("year", y.to_string()));
        }
    }
    let v = none_is_fine(net::json(&with(SUBDL, &q), &[("Accept", "application/json")]))?;
    if v["status"] == false {
        let e = crate::text::printable(&s(&v["error"])).chars().take(200).collect::<String>();
        let none = e.is_empty() || e.to_lowercase().contains("find") || e.to_lowercase().contains("found");
        return if none { Ok(Vec::new()) } else { Err(format!("SubDL says: {e}")) };
    }
    let all = v["subtitles"].as_array().into_iter().flatten().take(MOST_FOUND);
    Ok(all
        .filter_map(|r| {
            let to = s(&r["url"]);
            let mut names = vec![s(&r["release_name"])];
            names.extend(texts(&r["releases"]));
            names.retain(|n| !n.is_empty());
            to.starts_with('/').then(|| Sub {
                id: to.clone(),
                language: Some(language(&r["language"]))
                    .filter(|l| !l.is_empty())
                    .unwrap_or_else(|| language(&r["lang"])),
                release: release(&names, info),
                hearing_impaired: r["hi"] == true,
                url: format!("https://dl.subdl.com{to}"),
                format: "srt".into(),
                episode,
                ..Sub::default()
            })
        })
        .collect())
}

fn with(url: &str, q: &[(&str, String)]) -> String {
    format!("{url}?{}", q.iter().map(|(k, v)| format!("{k}={}", enc(v))).collect::<Vec<_>>().join("&"))
}

const SUBSOURCE: &str = "https://api.subsource.net/api/v1";

fn search_subsource(st: &Settings, info: &Info, langs: &[String]) -> Found {
    let series = info.kind.is_series();
    let episode = if series { Some(numbers(info)?) } else { None };
    let h = [("X-API-Key", st.subsource_key.trim()), ("Accept", "application/json")];
    let mut q: Vec<(&str, String)> = match imdb(info) {
        Some(i) => vec![("searchType", "imdb".into()), ("imdb", format!("tt{i:0>7}"))],
        None => vec![("searchType", "text".into()), ("q", info.title.clone())],
    };
    let by_id = q[0].1 == "imdb";
    if let Some((s, _)) = episode {
        q.push(("season", s.to_string()));
    }
    let v = none_is_fine(net::json(&with(&format!("{SUBSOURCE}/movies/search"), &q), &h))?;
    let fits = |x: &&Value| {
        let year = x["releaseYear"].as_i64().or_else(|| s(&x["releaseYear"]).parse().ok());
        by_id
            || plain(&s(&x["title"])) == plain(&info.title)
                && (series || info.year.is_none() || year.is_none() || year == info.year.map(i64::from))
    };
    let Some(film) = v["data"].as_array().into_iter().flatten().take(MOST_FOUND).find(fits) else {
        return Ok(Vec::new());
    };
    let film = s(&film["movieId"]);
    let mut out = Vec::new();
    for l in langs {
        let mut q = vec![
            ("movieId", film.clone()),
            ("language", lang::name(l).to_lowercase()),
            ("limit", "100".into()),
            ("page", "1".into()),
        ];
        if let Some((s, e)) = episode {
            q.push(("seasonNumber", s.to_string()));
            q.push(("episodeNumber", e.to_string()));
        }
        let v = none_is_fine(net::json(&with(&format!("{SUBSOURCE}/subtitles"), &q), &h))?;
        for r in v["data"].as_array().into_iter().flatten().take(MOST_FOUND) {
            let id = s(&r["subtitleId"]);
            if id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric()) {
                continue;
            }
            out.push(Sub {
                url: format!("{SUBSOURCE}/subtitles/{id}/download"),
                id,
                language: l.clone(),
                release: release(&texts(&r["releaseInfo"]), info),
                hearing_impaired: r["hearingImpaired"] == true,
                forced: r["foreignParts"] == true,
                format: "srt".into(),
                episode,
                ..Sub::default()
            });
        }
    }
    Ok(out)
}

/// The subtitle in an archive: the one for this episode, or the only one.
fn unpack(raw: &[u8], episode: Option<(u32, u32)>) -> Result<Vec<u8>, String> {
    let bad = |_| "the archive with the subtitle is damaged".to_owned();
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(raw)).map_err(bad)?;
    if z.len() > MOST_FOUND {
        return Err("the archive holds far too many files".into());
    }
    let mut all: Vec<(usize, String)> = Vec::new();
    for i in 0..z.len() {
        let f = z.by_index_raw(i).map_err(bad)?;
        let name = f.name().map_err(bad)?.rsplit(['/', '\\']).next().unwrap_or("").to_owned();
        if f.is_file()
            && !name.starts_with('.')
            && matches!(ext_of(&name).as_str(), "srt" | "ass" | "ssa" | "vtt" | "sub")
        {
            all.push((i, name));
        }
    }
    if let Some((season, number)) = episode {
        // A name without a number is only believed where nothing else is there.
        let alone = all.len() == 1;
        all.retain(|(_, n)| {
            let d = crate::detect::detect(&Path::new(n).with_extension("mkv"), None);
            if d.episodes.is_empty() {
                alone
            } else {
                d.episodes.contains(&number) && d.season.is_none_or(|s| s == season)
            }
        });
    }
    crate::text::rx!(PART, r"(?i)\b(?:cd|disc|part)[ ._-]?[12]\b");
    if all.len() > 1 && all.iter().all(|(_, n)| PART.is_match(n)) {
        return Err("this subtitle is for a video in two parts".into());
    }
    // Plain text first: every player shows it.
    all.sort_by_key(|(i, n)| (ext_of(n) != "srt", n.to_lowercase().contains("forced"), *i));
    let (i, _) = all.first().ok_or("the archive has no subtitle for this file")?;
    let mut out = Vec::new();
    z.by_index(*i).map_err(bad)?.take(MOST + 1).read_to_end(&mut out).map_err(|e| e.to_string())?;
    if out.len() as u64 > MOST { Err("the subtitle is far too large".into()) } else { Ok(out) }
}

/// What kind of subtitle a text is: an archive's isn't known before it is open.
pub fn format_of(data: &[u8]) -> &'static str {
    let head = String::from_utf8_lossy(&data[..data.len().min(4096)]);
    // SubViewer's lines: both times, with a comma between them.
    crate::text::rx!(OLD, r"(?m)^\d\d:\d\d:\d\d[.:]\d\d,\d\d:\d\d:\d\d");
    let head = head.trim_start_matches('\u{FEFF}').trim_start();
    if head.starts_with("[Script Info]") || head.contains("[Events]") {
        "ass"
    } else if head.starts_with("WEBVTT") {
        "vtt"
    } else if head.starts_with('{') || head.starts_with("[INFORMATION]") || OLD.is_match(head) {
        "sub"
    } else {
        "srt"
    }
}

/// Where a downloaded subtitle goes, by what it turned out to be.
pub fn path_of(video: &Path, x: &Sub, data: &[u8]) -> PathBuf {
    path_for(video, &Sub { format: format_of(data).into(), ..x.clone() })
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
        let key = [("X-API-Key", st.subsource_key.trim())];
        let headers: &[(&str, &str)] = if x.source == Source::SubSource { &key } else { &[] };
        net::fetch(&Ask { url: &x.url, headers, body: None }, 8 << 20)?
    };
    let data = if raw.starts_with(b"PK\x03\x04") && matches!(x.source, Source::SubDl | Source::SubSource) {
        unpack(&raw, x.episode)?
    } else if raw.starts_with(b"Rar!") {
        return Err("this subtitle comes in a RAR archive, which can't be opened here. Choose another".into());
    } else if raw.starts_with(&[0x1f, 0x8b]) {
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

/// Where a subtitle was saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kept {
    Inside,
    Beside,
    Both,
}

impl Kept {
    pub fn label(self) -> &'static str {
        match self {
            Kept::Inside => "inside the .wittyinfo file",
            Kept::Beside => "beside the video",
            Kept::Both => "inside the .wittyinfo file and beside the video",
        }
    }
    /// Where they go with this choice of details: a `.wittyinfo` is there so that few other files are.
    pub fn with(mode: Mode) -> Kept {
        match mode {
            Mode::Witty => Kept::Inside,
            Mode::Both => Kept::Both,
            Mode::Standard | Mode::None => Kept::Beside,
        }
    }
}

const THERE: &str = "It has one already";

/// What a person set about a subtitle before it was saved.
#[derive(Debug, Clone, Default)]
pub struct Set {
    pub timing: Timing,
    /// The one to show first among those of its language.
    pub default: bool,
    pub look: Option<Look>,
    /// Beside another of the same language and type, under the next number.
    pub another: bool,
}

/// Saves a downloaded subtitle where the choice of details says. Nothing that is there is replaced.
pub fn keep(video: &Path, x: &Sub, data: &[u8], mode: Mode) -> Result<Kept, String> {
    keep_as(video, x, data, mode, &Set::default())
}

/// The same with what a person set. A `.wittyinfo` keeps that beside the text. A file beside the video can't, so its
/// own times are changed; how it looks is left to the player there.
pub fn keep_as(video: &Path, x: &Sub, data: &[u8], mode: Mode, set: &Set) -> Result<Kept, String> {
    let to = path_of(video, x, data);
    let ext = ext_of(&to.to_string_lossy());
    let fits = witty_format::edit::SUBTITLE_EXTS.contains(&format!(".{ext}").as_str());
    // The format has no place for the oldest kinds.
    let want = if fits { Kept::with(mode) } else { Kept::Beside };
    let beside = || {
        let mut to = to.clone();
        let mut n = 2;
        while disk::exists(&to) {
            if !set.another || n > 99 {
                return Err(THERE.to_owned());
            }
            to = path_of(video, x, data).with_extension(format!("{n}.{ext}"));
            n += 1;
        }
        let moved;
        let data = if set.timing == Timing::default() {
            data
        } else {
            moved = retimed(&to_utf8(data), set.timing);
            moved.as_bytes()
        };
        crate::settings::write_whole(&to, data, false).map_err(|e| e.to_string())
    };
    match want {
        Kept::Beside => beside()?,
        Kept::Inside => put_inside(video, &to, x, data, set)?,
        Kept::Both => match (put_inside(video, &to, x, data, set), beside()) {
            (Ok(()), Ok(())) => {}
            // One place had it already: now both have.
            (Ok(()), Err(e)) | (Err(e), Ok(())) if e == THERE => {}
            (Err(e), _) | (_, Err(e)) => return Err(e),
        },
    }
    Ok(want)
}

fn put_inside(video: &Path, name: &Path, x: &Sub, data: &[u8], set: &Set) -> Result<(), String> {
    let path = video.with_extension("wittyinfo");
    let (mut p, _) = crate::metadata::open(&path, &witty_format::WITTYINFO)?;
    let stem = video.file_stem().unwrap_or_default().to_string_lossy();
    let name = name.file_name().unwrap_or_default().to_string_lossy();
    let first = format!("subtitles/{}", name.strip_prefix(&format!("{stem}.")).unwrap_or(&name));
    let there = |m: &str| {
        let listed = p.doc.get("/subtitles").and_then(Value::as_array);
        p.files.contains_key(m) || listed.into_iter().flatten().any(|s| s["file"] == m)
    };
    let mut member = first.clone();
    let mut n = 2;
    while there(&member) {
        // The same words again are of no use to anyone.
        if !set.another || p.files.get(&member).is_some_and(|b| b.as_slice() == data) {
            return Err(THERE.into());
        }
        let (a, b) = first.rsplit_once('.').unwrap_or((&first, "srt"));
        member = format!("{a}.{n}.{b}");
        n += 1;
    }
    let cut = p.doc.get("/cuts/0").is_none().then(|| crate::metadata::cut_of(video)).flatten();
    let mut style = None;
    p.change(|m| {
        style = set.look.as_ref().map(|l| submatch::put_look(m, l));
        if !m.contains_key("scope") {
            m.insert("scope".into(), "item".into());
        }
        if let Some(c) = cut {
            m.insert("cuts".into(), json!([c]));
        }
    })
    .map_err(|e| e.to_string())?;
    let mut entry = serde_json::Map::new();
    if let Some(l) = lang::code(&x.language) {
        entry.insert("language".into(), l.into());
    }
    entry.insert("kind".into(), Type::of(x).word().into());
    submatch::mark(&mut entry, set.timing, set.default, style);
    p.put_subtitle(&member, data.to_vec(), entry).map_err(|e| e.to_string())?;
    crate::metadata::save(&path, p, &mut crate::metadata::Written::default())
}

/// Languages of the subtitles in the video's `.wittyinfo`.
fn have_inside(video: &Path) -> Vec<String> {
    let Ok((p, _)) = crate::metadata::open(&video.with_extension("wittyinfo"), &witty_format::WITTYINFO) else {
        return Vec::new();
    };
    let all = p.doc.get("/subtitles").and_then(Value::as_array).into_iter().flatten();
    all.map(|s| s["language"].as_str().and_then(lang::code).unwrap_or("und").to_owned()).collect()
}

/// Languages a video has a subtitle for already, beside it or in its `.wittyinfo`.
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
        .chain(have_inside(video))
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
