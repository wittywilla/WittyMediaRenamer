//! Details beside the media: Witty's own files, those other media servers read, or both.
//!
//! Nothing a person wrote is replaced. A Witty file that others worked on only has its gaps filled, and an NFO this
//! program didn't write is left as it is.

use crate::disk;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use witty_format::{Format, Package, WITTYAUDIO, WITTYINFO, WITTYPLAY};

use crate::companies;
use crate::lookup::{ABSOLUTE, AIRED, Ep, Found, Order};
use crate::model::{Info, Kind};
use crate::rename::Made;
use crate::rename::write_detail as write_whole;
use crate::titles::{self, Names, Title};

const PROGRAM: &str = "WittyMediaRenamer";
const MARK: &str = "<!-- Written by WittyMediaRenamer -->";

/// Which details a job writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Mode {
    #[default]
    Witty,
    Standard,
    Both,
    None,
}

impl Mode {
    pub const ALL: [Mode; 4] = [Mode::Witty, Mode::Standard, Mode::Both, Mode::None];
    pub fn label(self) -> &'static str {
        match self {
            Mode::Witty => "One file",
            Mode::Standard => "Separate files",
            Mode::Both => "Both together",
            Mode::None => "No info or pictures",
        }
    }
    pub fn about(self) -> &'static str {
        match self {
            Mode::Witty => "For WittyMediaServer. One .wittyinfo file beside each video, with everything inside: info, posters, logos, chapters and subtitles. Music gets .wittyaudio and games .wittyplay",
            Mode::Standard => "For Plex, Jellyfin, Emby and Kodi. Files beside each video: an .nfo file with the info, pictures, and subtitles as .srt files",
            Mode::Both => "The .wittyinfo file and the separate files. Takes more room, and works with every server",
            Mode::None => "Only the file names change. Subtitles are still saved if you ask for them",
        }
    }
    pub fn from_key(s: &str) -> Option<Mode> {
        Mode::ALL.into_iter().find(|m| format!("{m:?}").to_lowercase() == s)
    }
    fn witty(self) -> bool {
        matches!(self, Mode::Witty | Mode::Both)
    }
    fn standard(self) -> bool {
        matches!(self, Mode::Standard | Mode::Both)
    }
}

/// What a job knows about a file when it writes its details.
#[derive(Debug, Clone, Copy)]
pub struct About<'a> {
    pub info: &'a Info,
    pub found: Option<&'a Found>,
    pub ep: Option<&'a Ep>,
    /// All names of the work, or of the show, when a person changed them. They come before what was found.
    pub names: Option<&'a Names>,
    /// The same for an episode's title in other languages.
    pub titles: Option<&'a [Title]>,
    pub orders: &'a [Order],
}

/// What is saved of what was found. A bare `bool` stands for the pictures, with the info.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Want {
    /// The story, the people, the genres and so on.
    pub info: bool,
    pub pictures: bool,
}

impl From<bool> for Want {
    fn from(pictures: bool) -> Want {
        Want { info: true, pictures }
    }
}

/// What was written, and what couldn't be.
#[derive(Debug, Default)]
pub struct Written {
    /// New files. One that was there and got its gaps filled isn't among them.
    pub made: Vec<Made>,
    pub changed: usize,
    pub problems: Vec<String>,
}

fn clip(s: &str, most: usize) -> String {
    s.chars().filter(|c| !c.is_control() || *c == '\n').take(most).collect::<String>().trim().to_owned()
}

fn arr(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

fn with_ext(file: &Path, tail: &str) -> PathBuf {
    let n = file.file_name().unwrap_or_default().to_string_lossy();
    let e = crate::text::ext_of(&n);
    let stem = if e.is_empty() { &n[..] } else { &n[..n.len() - e.len() - 1] };
    file.with_file_name(format!("{stem}{tail}"))
}

fn is_day(d: &str) -> bool {
    d.parse::<jiff::civil::Date>().is_ok()
}

/// The show's own folder, only when its name says so: a download folder never gets a show's files.
pub fn show_dir(file: &Path, title: &str) -> Option<PathBuf> {
    let dir = file.parent()?;
    let n = |d: &Path| d.file_name().unwrap_or_default().to_string_lossy().into_owned();
    crate::text::rx!(SEASON, r"(?i)^(?:season|series|staffel|saison|specials?|s)[\s._-]*\d*$");
    let dir = if SEASON.is_match(&n(dir)) { dir.parent()? } else { dir };
    crate::text::rx!(TAIL, r"\s*[\[({].*$");
    let (a, b) = (crate::text::key(&TAIL.replace(&n(dir), "")), crate::text::key(&crate::text::safe(title)));
    (!b.is_empty() && a == b).then(|| dir.to_path_buf())
}

// ---------------------------------------------------------------- Witty files

/// How a file that is there reads, if it is small enough to be what it should be.
pub(crate) fn read_there(path: &Path, most: u64) -> std::io::Result<Vec<u8>> {
    if disk::metadata(path)?.len() > most {
        return Err(std::io::Error::other("it is far too large for what it should be"));
    }
    disk::read(path)
}

/// Reads a Witty file. With many subtitles it may be large, so what a large one holds is looked at before it is read.
pub(crate) fn read_witty(path: &Path) -> std::io::Result<Vec<u8>> {
    if disk::metadata(path)?.len() > witty_format::limits::MAX_FILE {
        witty_format::archive::Archive::open(disk::File::open(path)?).map_err(std::io::Error::other)?;
    }
    disk::read(path)
}

pub(crate) fn open(path: &Path, format: &'static Format) -> Result<(Package, bool), String> {
    match read_witty(path) {
        Ok(b) => {
            let p = Package::load(&b).map_err(|e| format!("{} was left alone: {e}", path.display()))?;
            // Ours to correct only while no one else worked on it.
            let makers = p.doc.get("/record/makers").and_then(Value::as_array).cloned().unwrap_or_default();
            let ours = !makers.is_empty() && makers.iter().all(|m| m["name"] == PROGRAM);
            Ok((p, ours))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok((Package::new(format), true)),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

fn fill(m: &mut Map<String, Value>, key: &str, with: Map<String, Value>, replace: bool) {
    let Some(part) = m.entry(key).or_insert_with(|| json!({})).as_object_mut() else { return };
    for (k, v) in with {
        let empty = v.is_null()
            || v == ""
            || v.as_array().is_some_and(Vec::is_empty)
            || v.as_object().is_some_and(Map::is_empty);
        if !empty && (replace || !part.contains_key(&k)) {
            part.insert(k, v);
        }
    }
    if part.is_empty() {
        m.shift_remove(key);
    }
}

fn obj(v: Value) -> Map<String, Value> {
    match v {
        Value::Object(m) => m,
        _ => Map::new(),
    }
}

fn list(v: &[String]) -> Value {
    v.iter().map(|s| clip(s, 200)).filter(|s| !s.is_empty()).take(50).collect::<Vec<_>>().into()
}

pub(crate) fn save(path: &Path, mut p: Package, out: &mut Written) -> Result<(), String> {
    let now = jiff::Timestamp::now().to_string();
    p.stamp("", PROGRAM, env!("CARGO_PKG_VERSION"), &now).map_err(|e| e.to_string())?;
    if !p.changed() {
        return Ok(());
    }
    let new = !disk::exists(path);
    let bytes = p.to_bytes().map_err(|e| format!("{}: {e}", path.display()))?;
    write_whole(path, &bytes, false).map_err(|e| format!("{}: {e}", path.display()))?;
    if new {
        out.made.extend(Made::of(path));
    } else {
        out.changed += 1;
    }
    Ok(())
}

fn people(m: &mut Map<String, Value>, found: &Found) {
    // Networks and studios are listed there too, and don't count.
    let someone = arr(&m.get("credits").cloned().unwrap_or_default()).iter().any(|c| !companies::is_role(&c["role"]));
    let nobody = found.people.is_empty() || (m.contains_key("people") && !m.contains_key("credits"));
    if someone || nobody {
        return;
    }
    let mut ids: Vec<(String, String)> = Vec::new();
    let mut credits = Vec::new();
    for p in found.people.iter().filter(|p| !p.name.is_empty()).take(100) {
        let id = match ids.iter().find(|(n, _)| *n == p.name) {
            Some((_, id)) => id.clone(),
            None => {
                let id = format!("person{}", ids.len() + 1);
                ids.push((p.name.clone(), id.clone()));
                id
            }
        };
        let mut c = json!({"id": format!("credit{}", credits.len() + 1), "person": id, "role": p.role});
        if !p.character.is_empty() {
            c["character"] = clip(&p.character, 200).into();
        }
        credits.push(c);
    }
    let who = ids.iter().map(|(n, id)| json!({"id": id, "name": clip(n, 200)})).collect();
    for (k, mut new) in [("people", who), ("credits", credits)] {
        if let Some(old) = m.get_mut(k).and_then(Value::as_array_mut) {
            new.append(old);
        }
        m.insert(k.into(), new.into());
    }
}

fn source(m: &mut Map<String, Value>, found: &Found) {
    let Some(record) = m.entry("record").or_insert_with(|| json!({})).as_object_mut() else { return };
    let Some(sources) = record.entry("sources").or_insert_with(|| json!([])).as_array_mut() else { return };
    if !sources.iter().any(|s| s["label"] == found.source.label()) && sources.len() < 100 {
        sources.push(
            json!({"id": format!("source{}", sources.len() + 1), "kind": "service", "label": found.source.label()}),
        );
    }
}

fn art(p: &mut Package, role: &str, url: &str, out: &mut Written) {
    if url.is_empty() || !p.pictures_of(role).is_empty() {
        return;
    }
    match crate::net::picture(url).and_then(|b| p.put_picture(role, b, false).map_err(|e| e.to_string())) {
        // The title's own logo comes from Wikimedia Commons too.
        Ok(_) => {
            if let Some(f) = p.pictures_of(role).first() {
                companies::credit(p, f, url);
            }
        }
        Err(e) => out.problems.push(format!("The {role} picture was left out: {e}")),
    }
}

fn ids_of(info: &Info, episode: bool) -> Value {
    // For an episode the ids are its show's: they go under `partOf`.
    let _ = episode;
    let m: Map<String, Value> =
        info.ids.iter().filter(|(_, v)| !v.is_empty()).map(|(k, v)| (k.clone(), clip(v, 200).into())).collect();
    m.into()
}

/// Puts titles in other languages where the format has them. `title` is the file's own. A list a person changed is the
/// whole list: what isn't in it goes.
fn translated(m: &mut Map<String, Value>, title: &str, list: &[Title], by_hand: bool, ours: bool) {
    let usual = |t: &str| witty_format::lang::canonical(t).unwrap_or_else(|| t.to_owned());
    // Whose words the file's own are, when a source says so. Many languages may share a title; English comes first.
    let same = |t: &&Title| t.text == title;
    let own = list.iter().filter(same).find(|t| t.lang == "en").or(list.iter().find(same)).map(|t| t.lang.clone());
    if ours && let Some(l) = &own {
        m.insert("language".into(), l.clone().into());
    }
    let own = own.or_else(|| m.get("language").and_then(Value::as_str).map(usual));
    // A title that is the same needs no line: without one, the file's own is shown.
    let mut list: Vec<&Title> =
        list.iter().filter(|t| Some(&t.lang) != own.as_ref() && (by_hand || t.text != title)).collect();
    // A reader of `ja-JP` is given the first that is Japanese: the plain tag has to come before `ja-Latn`.
    list.sort_by_key(|t| t.lang.len());
    if list.is_empty() && !(by_hand && m.contains_key("translations")) {
        return;
    }
    let Some(all) = m.entry("translations").or_insert_with(|| json!({})).as_object_mut() else { return };
    if by_hand {
        for (_, t) in all.iter_mut().filter(|(k, _)| !list.iter().any(|t| t.lang == usual(k))) {
            if let Some(t) = t.as_object_mut() {
                if let Some(d) = t.get_mut("details").and_then(Value::as_object_mut) {
                    d.shift_remove("title");
                }
                t.retain(|_, v| v.as_object().is_none_or(|o| !o.is_empty()));
            }
        }
        all.retain(|_, t| t.as_object().is_none_or(|o| !o.is_empty()));
    }
    for t in list {
        let key = all.keys().find(|k| usual(k) == t.lang).cloned().unwrap_or_else(|| t.lang.clone());
        if !all.contains_key(&key) && all.len() >= 200 {
            break;
        }
        let Some(one) = all.entry(key).or_insert_with(|| json!({})).as_object_mut() else { continue };
        let d = json!({"title": clip(&t.text, 200), "overview": clip(&t.overview, 20_000)});
        fill(one, "details", obj(d), ours || by_hand);
    }
    if all.is_empty() {
        m.shift_remove("translations");
    }
}

/// Where a Witty file has the name its file had at first.
pub const FILE_KEY: &str = "wittymediarenamer.file";

/// Keeps the old name. One that is there already is older still, and stays.
fn called(m: &mut Map<String, Value>, file: &Path, was: Option<&str>) {
    let Some(was) = was.filter(|w| !w.is_empty() && file.file_name().is_none_or(|n| n.to_string_lossy() != *w)) else {
        return;
    };
    let Some(all) = m.entry("extensions").or_insert_with(|| json!({})).as_object_mut() else { return };
    let Some(own) = all.entry(FILE_KEY).or_insert_with(|| json!({})).as_object_mut() else { return };
    if !own.contains_key("originalName") {
        own.insert("originalName".into(), clip(was, 500).into());
    }
}

/// All names of what the file itself is.
fn all_names(m: &mut Map<String, Value>, title: &str, a: &About<'_>, ours: bool) {
    let none = Names::default();
    let n = a.names.or(a.found.map(|f| &*f.names)).unwrap_or(&none);
    translated(m, title, &n.titles, a.names.is_some(), ours);
    titles::put_extra(m, n, title, a.names.is_some(), false);
}

fn its_companies(p: &mut Package, a: &About<'_>, artwork: bool, out: &mut Written) {
    if let Some(n) = a.names.or(a.found.map(|f| &*f.names)) {
        companies::store(p, n, a.names.is_some() && n.own_companies, artwork, out);
    }
}

/// The witty file that keeps the names: the show's for an episode, when it has one.
pub fn names_there(file: &Path, info: &Info) -> (Option<Names>, Option<Names>) {
    let read = |p: PathBuf| Some(titles::read(&Value::Object(package(&p)?.doc.manifest.clone())));
    let own = read(own_file(file, info));
    if !info.kind.is_series() {
        return (own, None);
    }
    // An episode's file has the show's names by service, and its own title in other languages.
    let show = show_dir(file, &info.title).and_then(|d| read(d.join("show.wittyinfo")));
    let from_own = own.as_ref().map(|o| Names { titles: Vec::new(), ..o.clone() });
    (show.or(from_own), own.map(|o| Names { titles: o.titles, ..Names::default() }))
}

fn package(p: &Path) -> Option<Package> {
    Package::load(&read_witty(p).ok()?).ok()
}

fn own_file(file: &Path, info: &Info) -> PathBuf {
    with_ext(
        file,
        match info.kind {
            Kind::Music | Kind::Audiobook => ".wittyaudio",
            Kind::Game => ".wittyplay",
            _ => ".wittyinfo",
        },
    )
}

/// The witty file that keeps the logos of a media file: the show's, when it has one.
pub fn witty_beside(file: &Path, info: &Info) -> Option<Package> {
    let show = info.kind.is_series().then(|| show_dir(file, &info.title)).flatten();
    show.and_then(|d| package(&d.join("show.wittyinfo"))).or_else(|| package(&own_file(file, info)))
}

/// How long a file is, and its fingerprint: what tells the format which file its times are for.
pub fn cut_of(file: &Path) -> Option<Value> {
    let d = crate::probe::duration(file)?;
    let print = disk::File::open(file).ok().and_then(|f| witty_format::fit::fingerprint(f).ok());
    Some(witty_format::edit::cut("base", d, print.as_ref().map(|(p, _)| p.as_str())))
}

fn witty_video(file: &Path, a: &About<'_>, artwork: bool, was: Option<&str>, out: &mut Written) -> Result<(), String> {
    let i = a.info;
    let path = with_ext(file, ".wittyinfo");
    let (mut p, ours) = open(&path, &WITTYINFO)?;
    let before = p.doc.get("/work/ids").cloned();
    let series = i.kind.is_series();
    let kind = match i.kind {
        k if k.is_series() => "episode",
        Kind::Movie => "film",
        Kind::Disc => "disc",
        _ => "video",
    };
    let title = if series { &i.episode_title } else { &i.title };
    let mut work = json!({"kind": kind, "title": clip(title, 200)});
    let mut details = json!({"title": clip(title, 200), "edition": clip(&i.edition, 200)});
    if series {
        work["season"] = i.season.map(Value::from).unwrap_or_default();
        work["episode"] = i.episode().map(Value::from).unwrap_or_default();
        work["partOf"] = json!({"title": clip(&i.title, 200), "ids": ids_of(i, true)});
        work["partOf"].as_object_mut().expect("an object").insert("kind".into(), "show".into());
        if let Some(e) = a.ep {
            details["overview"] = clip(&e.overview, 20_000).into();
            work["ids"] = match a.found.map(|f| f.source) {
                Some(crate::lookup::Source::TvMaze) => json!({"tvmaze": clip(&e.id, 200)}),
                Some(crate::lookup::Source::Tmdb) => json!({"tmdb": clip(&e.id, 200)}),
                Some(crate::lookup::Source::Tvdb) => json!({"tvdb": clip(&e.id, 200)}),
                _ => json!({}),
            };
        }
        if is_day(&i.date) {
            details["releaseDate"] = i.date.clone().into();
        }
    } else {
        work["year"] = i.year.map(Value::from).unwrap_or_default();
        work["ids"] = ids_of(i, false);
        details["year"] = i.year.map(Value::from).unwrap_or_default();
        if is_day(&i.date) {
            details["releaseDate"] = i.date.clone().into();
        }
        if i.kind == Kind::Creator {
            details["studios"] = list(std::slice::from_ref(&i.channel));
            if !i.video_id.is_empty() {
                details["links"] = json!([{"label": "YouTube", "url": format!("https://www.youtube.com/watch?v={}", crate::net::enc(&i.video_id))}]);
            }
        }
        if let Some(f) = a.found {
            details["overview"] = clip(&f.overview, 20_000).into();
            details["tagline"] = clip(&f.tagline, 200).into();
            details["originalTitle"] = clip(&f.original_title, 200).into();
            details["genres"] = list(&f.genres);
            details["countries"] = list(&f.countries);
            details["contentRating"] = clip(&f.content_rating, 200).into();
            details["collection"] = clip(&f.collection, 200).into();
            if i.kind != Kind::Creator {
                details["studios"] = list(&f.studios);
            }
            if is_day(&f.released) {
                details["releaseDate"] = f.released.clone().into();
            }
        }
    }
    let cut =
        if p.doc.get("/cuts/0").is_none() && disk::is_file(file) && i.kind != Kind::Disc { cut_of(file) } else { None };
    p.change(|m| {
        if !m.contains_key("scope") {
            m.insert("scope".into(), "item".into());
        }
        fill(m, "work", obj(work), ours);
        if let Some(c) = cut {
            m.insert("cuts".into(), json!([c]));
        }
        fill(m, "details", obj(details), ours);
        if series {
            let known = a.found.zip(a.ep).and_then(|(f, e)| f.episode_titles.get(&e.id)).map_or(&[][..], Vec::as_slice);
            translated(m, title, a.titles.unwrap_or(known), a.titles.is_some(), ours);
            if let Some(n) = a.names.or(a.found.map(|f| &*f.names)) {
                titles::put_extra(m, n, &i.title, a.names.is_some(), true);
            }
        } else {
            all_names(m, title, a, ours);
        }
        called(m, file, was);
        if i.kind == Kind::Disc && !i.disc_kind.is_empty() {
            let mut d = json!({"kind": i.disc_kind});
            if let Some(n) = i.disc.filter(|n| *n > 0) {
                d["number"] = n.into();
            }
            fill(m, "disc", obj(d), ours);
        }
        if let Some(f) = a.found {
            if !series {
                people(m, f);
            }
            source(m, f);
        }
    })
    .map_err(|e| format!("{}: {e}", path.display()))?;
    // It was taken for something else before: those pictures aren't of this one.
    let now = p.doc.get("/work/ids").cloned();
    let other = |a: &Value, b: &Value| {
        let (Some(a), Some(b)) = (a.as_object(), b.as_object()) else { return false };
        let shared: Vec<bool> = a.iter().filter_map(|(k, v)| b.get(k).map(|w| w == v)).collect();
        !shared.is_empty() && !shared.contains(&true)
    };
    if ours && before.zip(now).is_some_and(|(a, b)| other(&a, &b)) {
        for role in ["poster", "backdrop", "logo", "thumb"] {
            if !p.pictures_of(role).is_empty() {
                p.remove_pictures(role, None).map_err(|e| e.to_string())?;
            }
        }
    }
    if artwork {
        match (series, a.found, a.ep) {
            (true, _, Some(e)) => art(&mut p, "thumb", &e.image, out),
            (false, Some(f), _) => {
                art(&mut p, if i.kind == Kind::Creator { "thumb" } else { "poster" }, &f.poster, out);
                art(&mut p, "backdrop", &f.backdrop, out);
                art(&mut p, "logo", &f.logo, out);
            }
            _ => {}
        }
    }
    // A show's are in its own file, once for all its episodes.
    if !series || show_dir(file, &i.title).is_none() {
        its_companies(&mut p, a, artwork, out);
    }
    save(&path, p, out)
}

/// The kinds of order the format knows, and our own words for the rest (see docs/proposals).
fn order_kind(o: &Order) -> &'static str {
    let l = o.label.to_lowercase();
    match o.key.as_str() {
        AIRED => "aired",
        ABSOLUTE => "x-absolute",
        _ if !o.region.is_empty() => "x-region",
        _ if l.contains("disc") || l.contains("dvd") => "disc",
        _ if l.contains("story") => "story",
        _ => "x-other",
    }
}

fn witty_show(dir: &Path, a: &About<'_>, artwork: bool, out: &mut Written) -> Result<(), String> {
    let (Some(f), path) = (a.found, dir.join("show.wittyinfo")) else { return Ok(()) };
    let (mut p, ours) = open(&path, &WITTYINFO)?;
    let mut details = json!({
        "title": clip(&f.title, 200), "originalTitle": clip(&f.original_title, 200), "year": f.year,
        "overview": clip(&f.overview, 20_000), "tagline": clip(&f.tagline, 200), "genres": list(&f.genres),
        "studios": list(&f.studios), "countries": list(&f.countries), "contentRating": clip(&f.content_rating, 200),
    });
    if is_day(&f.released) {
        details["releaseDate"] = f.released.clone().into();
    }
    let ids: Map<String, Value> = f.ids.iter().map(|(k, v)| (k.clone(), clip(v, 200).into())).collect();
    let work = json!({"kind": "show", "title": clip(&f.title, 200), "year": f.year, "ids": ids});
    // One order alone is what everyone has.
    let orders: Vec<Value> = if a.orders.len() < 2 {
        Vec::new()
    } else {
        a.orders
            .iter()
            .take(12)
            .enumerate()
            .map(|(n, o)| {
                // Each step names the episode as first aired, in the order this list plays them.
                let mut aired: HashMap<&str, &Ep> = HashMap::new();
                for x in &a.orders[0].eps {
                    aired.entry(&x.id).or_insert(x);
                }
                let mut eps: Vec<&Ep> = o.eps.iter().filter(|e| e.season > 0).collect();
                eps.sort_by_key(|e| (e.season, e.number));
                let items: Vec<Value> = eps
                    .iter()
                    .filter_map(|e| aired.get(e.id.as_str()).map(|x| (*x, e)))
                    .take(2000)
                    .map(|(x, e)| {
                        let mut v = json!({"season": x.season, "episode": x.number});
                        if n > 0 && (x.season, x.number) != (e.season, e.number) {
                            v["note"] = format!("S{:02}E{:02} in this order", e.season, e.number).into();
                        }
                        v
                    })
                    .collect();
                json!({"id": format!("order{}", n + 1), "kind": order_kind(o), "label": clip(&o.label, 200), "items": items})
            })
            .filter(|o| o["items"].as_array().is_some_and(|i| !i.is_empty()))
            .collect()
    };
    p.change(|m| {
        if !m.contains_key("scope") {
            m.insert("scope".into(), "show".into());
        }
        fill(m, "work", obj(work), ours);
        fill(m, "details", obj(details), ours);
        all_names(m, &f.title, a, ours);
        people(m, f);
        source(m, f);
        if !orders.is_empty() && (ours || !m.contains_key("orders")) {
            m.insert("orders".into(), orders.into());
        }
    })
    .map_err(|e| format!("{}: {e}", path.display()))?;
    if artwork {
        art(&mut p, "poster", &f.poster, out);
        art(&mut p, "backdrop", &f.backdrop, out);
        art(&mut p, "logo", &f.logo, out);
    }
    its_companies(&mut p, a, artwork, out);
    save(&path, p, out)
}

fn witty_audio(file: &Path, a: &About<'_>, artwork: bool, was: Option<&str>, out: &mut Written) -> Result<(), String> {
    let i = a.info;
    let path = with_ext(file, ".wittyaudio");
    let (mut p, ours) = open(&path, &WITTYAUDIO)?;
    let book = i.kind == Kind::Audiobook;
    let word = if book { "audiobook" } else { "song" };
    let title = if book && !i.episode_title.is_empty() { &i.episode_title } else { &i.title };
    let work = json!({"kind": word, "title": clip(title, 200), "year": i.year, "ids": ids_of(i, false)});
    let mut details = json!({
        "title": clip(title, 200), "year": i.year, "artists": list(std::slice::from_ref(&i.artist)),
        "album": clip(if book { &i.title } else { &i.album }, 200), "albumArtist": clip(&i.album_artist, 200),
        "track": i.track, "disc": i.disc, "genres": list(std::slice::from_ref(&i.genre)),
    });
    if let Some(f) = a.found.filter(|f| !f.genres.is_empty()) {
        details["genres"] = list(&f.genres);
    }
    let cut = if p.doc.get("/cuts/0").is_none() { cut_of(file) } else { None };
    p.change(|m| {
        if !m.contains_key("scope") {
            m.insert("scope".into(), word.into());
        }
        fill(m, "work", obj(work), ours);
        if let Some(c) = cut {
            m.insert("cuts".into(), json!([c]));
        }
        fill(m, "details", obj(details), ours);
        all_names(m, title, a, ours);
        called(m, file, was);
        if let Some(f) = a.found {
            source(m, f);
        }
    })
    .map_err(|e| format!("{}: {e}", path.display()))?;
    if artwork && let Some(f) = a.found {
        art(&mut p, "front", &f.poster, out);
    }
    its_companies(&mut p, a, artwork, out);
    save(&path, p, out)
}

fn witty_game(file: &Path, a: &About<'_>, was: Option<&str>, out: &mut Written) -> Result<(), String> {
    let i = a.info;
    let path = with_ext(file, ".wittyplay");
    let (mut p, ours) = open(&path, &WITTYPLAY)?;
    let homebrew = i.flags.to_lowercase().contains("homebrew") || i.flags.contains("Aftermarket");
    let mut ids = ids_of(i, false);
    if !i.serial.is_empty() {
        ids["serial"] = i.serial.clone().into();
    }
    let work = json!({"kind": if homebrew { "homebrew" } else { "game" }, "title": clip(&i.title, 200), "year": i.year, "ids": ids});
    let details = json!({"title": clip(&i.title, 200), "console": i.system, "year": i.year.filter(|y| *y >= 1950)});
    let version = if p.doc.get("/versions/0").is_none() {
        let mut prints = Vec::new();
        if let Ok((h, size)) = disk::File::open(file).and_then(witty_format::fit::fingerprint) {
            prints.push(json!({"kind": "sha256-headtail-v1", "value": h, "size": size}));
        }
        if let Some(sum) = crate::games::sums(file, &i.system) {
            let mut c = json!({"kind": "crc32", "value": format!("{:08x}", sum.crc), "of": sum.of, "size": sum.size});
            if sum.of == "file" {
                c.as_object_mut().expect("an object").shift_remove("of");
            }
            prints.push(c);
        }
        let langs: Vec<&str> = i.language.split([',', '+']).filter_map(crate::lang::code).collect();
        let v = json!({"id": "v1", "region": i.region, "languages": langs, "revision": i.revision, "serial": i.serial, "fingerprints": prints});
        Some(
            v.as_object()
                .expect("an object")
                .iter()
                .filter(|(_, v)| **v != "" && v.as_array().is_none_or(|a| !a.is_empty()))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect::<Map<_, _>>(),
        )
    } else {
        None
    };
    p.change(|m| {
        fill(m, "work", obj(work), ours);
        if let Some(v) = version {
            m.insert("versions".into(), json!([v]));
        }
        fill(m, "details", obj(details), ours);
        all_names(m, &i.title, a, ours);
        called(m, file, was);
        if let Some(f) = a.found {
            source(m, f);
        }
    })
    .map_err(|e| format!("{}: {e}", path.display()))?;
    its_companies(&mut p, a, true, out);
    save(&path, p, out)
}

// ---------------------------------------------------------------- what other servers read

pub fn esc(s: &str) -> String {
    let mut o = String::new();
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            // XML can't hold these at all, escaped or not.
            c if c.is_control() && c != '\n' && c != '\t' => {}
            '\u{FFFE}' | '\u{FFFF}' => {}
            c => o.push(c),
        }
    }
    o
}

/// Of genres, studios and countries. An answer with a million of them makes no file of that size.
const MOST: usize = 50;

struct Nfo(String, &'static str);

impl Nfo {
    fn new(root: &'static str) -> Nfo {
        Nfo(format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n{MARK}\n<{root}>\n"), root)
    }
    fn tag(&mut self, k: &str, v: impl ToString) {
        let v = v.to_string();
        if !v.trim().is_empty() {
            let v: String = v.trim().chars().take(20_000).collect();
            let _ = writeln!(self.0, "  <{k}>{}</{k}>", esc(&v));
        }
    }
    fn num(&mut self, k: &str, v: Option<impl ToString>) {
        if let Some(v) = v {
            self.tag(k, v);
        }
    }
    fn ids<'a>(&mut self, ids: impl Iterator<Item = (&'a String, &'a String)>) {
        let known = ["tmdb", "imdb", "tvdb", "tvmaze", "wikidata", "youtube"];
        for (n, (k, v)) in ids.filter(|(k, _)| known.contains(&k.as_str())).enumerate() {
            let first = if n == 0 { " default=\"true\"" } else { "" };
            let _ = writeln!(self.0, "  <uniqueid type=\"{}\"{first}>{}</uniqueid>", esc(k), esc(v));
        }
    }
    fn found(&mut self, f: &Found) {
        self.tag("originaltitle", &f.original_title);
        self.tag("plot", &f.overview);
        self.tag("tagline", &f.tagline);
        self.tag("mpaa", &f.content_rating);
        for g in f.genres.iter().take(MOST) {
            self.tag("genre", g);
        }
        for s in f.studios.iter().take(MOST) {
            self.tag("studio", s);
        }
        for c in f.countries.iter().take(MOST) {
            self.tag("country", c);
        }
        if !f.collection.is_empty() {
            let _ = writeln!(self.0, "  <set>\n    <name>{}</name>\n  </set>", esc(&f.collection));
        }
        for p in f.people.iter().take(2 * MOST) {
            match p.role.as_str() {
                "director" => self.tag("director", &p.name),
                "writer" => self.tag("credits", &p.name),
                "actor" | "voice" => {
                    let _ = writeln!(
                        self.0,
                        "  <actor>\n    <name>{}</name>\n    <role>{}</role>\n  </actor>",
                        esc(&p.name),
                        esc(&p.character)
                    );
                }
                _ => {}
            }
        }
    }
    fn episode_id(&mut self, f: &Found, id: &str) {
        let by = f.source.label().to_lowercase();
        let _ = writeln!(self.0, "  <uniqueid type=\"{}\" default=\"true\">{}</uniqueid>", by.trim_start_matches("the"), esc(id));
    }
    /// Without the lines a file begins with.
    fn part(self) -> String {
        let all = self.done();
        all.split_once(MARK).map_or(all.clone(), |(_, rest)| rest.trim_start().to_owned())
    }
    fn done(mut self) -> String {
        let _ = writeln!(self.0, "</{}>", self.1);
        self.0
    }
}

/// Whether the `.nfo` here is this program's own and about something else: a title that was wrong, and is corrected now.
fn fresh(nfo: &Path, a: &About<'_>) -> bool {
    let Ok(b) = read_there(nfo, 16 << 20) else { return false };
    let old = String::from_utf8_lossy(&b).into_owned();
    if !old.contains(MARK) || !old.contains("<uniqueid") {
        return false;
    }
    let ids: Vec<&String> = match a.ep {
        Some(e) => vec![&e.id],
        None => a.info.ids.values().collect(),
    };
    !ids.is_empty() && !ids.iter().any(|i| !i.is_empty() && old.contains(&format!(">{}</uniqueid>", esc(i))))
}

/// Takes away the pictures that came with the title that was here: those saved right after its `.nfo`. Any other may be a
/// person's own, so it stays.
fn gone(nfo: &Path, base: &Path) {
    let when = |p: &Path| disk::metadata(p).ok()?.modified().ok();
    let Some(then) = when(nfo) else { return };
    for e in [".jpg", ".png", ".webp", ".jpeg"] {
        let mut p = base.as_os_str().to_owned();
        p.push(e);
        let p = Path::new(&p);
        let with_it = when(p).is_some_and(|t| t.duration_since(then).is_ok_and(|d| d.as_secs() < 120));
        if with_it {
            let _ = disk::remove_file(p);
        }
    }
}

/// Writes a text file, unless one is there that this program didn't write.
fn text_file(path: &Path, text: &str, out: &mut Written) {
    let there = read_there(path, 16 << 20).map(|b| String::from_utf8_lossy(&b).into_owned());
    let new = match there {
        Ok(old) if old == text => return,
        Ok(old) if !old.contains(MARK) => {
            out.problems.push(format!(
                "{} was made by something else, so it was left alone",
                path.file_name().unwrap_or_default().to_string_lossy()
            ));
            return;
        }
        Ok(_) => false,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
        Err(e) => return out.problems.push(format!("{}: {e}", path.display())),
    };
    match write_whole(path, text.as_bytes(), false) {
        Ok(()) if new => out.made.extend(Made::of(path)),
        Ok(()) => out.changed += 1,
        Err(e) => out.problems.push(format!("{}: {e}", path.display())),
    }
}

/// Saves a picture as `<base>.jpg` (or what it is), unless one is there.
fn picture_file(base: &Path, url: &str, out: &mut Written) {
    let with = |e: &str| {
        let mut p = base.as_os_str().to_owned();
        p.push(e);
        PathBuf::from(p)
    };
    if url.is_empty() || [".jpg", ".png", ".webp", ".jpeg"].iter().any(|e| disk::exists(with(e))) {
        return;
    }
    match crate::net::picture(url) {
        Ok(b) => {
            let p = with(witty_format::edit::picture_ext(&b).unwrap_or(".jpg"));
            match write_whole(&p, &b, false) {
                Ok(()) => out.made.extend(Made::of(&p)),
                Err(e) => out.problems.push(format!("{}: {e}", p.display())),
            }
        }
        Err(e) => out.problems.push(format!("A picture was left out: {e}")),
    }
}

fn standard(file: &Path, a: &About<'_>, want: Want, out: &mut Written) {
    let artwork = want.pictures;
    let text_file = |path: &Path, text: &str, out: &mut Written| {
        if want.info {
            text_file(path, text, out);
        }
    };
    let i = a.info;
    let nfo = with_ext(file, ".nfo");
    match i.kind {
        k if k.is_series() => {
            // Of another episode or show than the one that was here: its picture goes too.
            let other = fresh(&nfo, a);
            if other {
                gone(&nfo, &with_ext(file, "-thumb"));
            }
            // A file with several episodes has a part for each, one after the other.
            let listed = |n: u32| {
                let first = a.ep?;
                let at = a.orders.iter().find(|o| o.eps.iter().any(|e| e.id == first.id && Some(e.season) == i.season && e.number == first.number))?;
                at.eps.iter().find(|e| Some(e.season) == i.season && e.number == n)
            };
            let mut whole = String::new();
            for (n, number) in i.episodes.iter().enumerate().skip(1) {
                let Some(e) = listed(*number) else { continue };
                let mut x = Nfo::new("episodedetails");
                x.tag("title", if e.title.is_empty() { format!("Episode {number}") } else { e.title.clone() });
                x.tag("showtitle", &i.title);
                x.num("season", i.season);
                x.tag("episode", number);
                x.tag("aired", &e.aired);
                x.tag("plot", &e.overview);
                if let Some(f) = a.found {
                    x.episode_id(f, &e.id);
                }
                debug_assert!(n > 0);
                whole.push_str(&x.part());
            }
            let parted = !whole.is_empty();
            let mut x = Nfo::new("episodedetails");
            x.tag(
                "title",
                if parted && let Some(e) = a.ep.filter(|e| !e.title.is_empty()) {
                    e.title.clone()
                } else if i.episode_title.is_empty() {
                    format!("Episode {}", i.episode().unwrap_or(0))
                } else {
                    i.episode_title.clone()
                },
            );
            x.tag("showtitle", &i.title);
            x.num("season", i.season);
            x.num("episode", i.episode());
            if let [_, .., last] = i.episodes[..]
                && !parted
            {
                x.tag("episodenumberend", last);
            }
            x.tag("aired", &i.date);
            if let Some(e) = a.ep {
                x.tag("plot", &e.overview);
                if let Some(f) = a.found {
                    x.episode_id(f, &e.id);
                }
            }
            text_file(&nfo, &(x.done() + &whole), out);
            if artwork && let Some(e) = a.ep {
                picture_file(&with_ext(file, "-thumb"), &e.image, out);
            }
            if let (Some(f), Some(dir)) = (a.found, show_dir(file, &i.title)) {
                let path = dir.join("tvshow.nfo");
                if !disk::exists(&path) {
                    let mut x = Nfo::new("tvshow");
                    x.tag("title", &f.title);
                    x.num("year", f.year);
                    x.tag("premiered", &f.released);
                    x.found(f);
                    x.ids(f.ids.iter());
                    text_file(&path, &x.done(), out);
                }
                if artwork {
                    picture_file(&dir.join("poster"), &f.poster, out);
                    picture_file(&dir.join("fanart"), &f.backdrop, out);
                    picture_file(&dir.join("clearlogo"), &f.logo, out);
                }
            }
        }
        Kind::Movie | Kind::Disc | Kind::Creator | Kind::Other => {
            let mut x = Nfo::new("movie");
            x.tag("title", &i.title);
            x.num("year", i.year);
            x.tag(
                "premiered",
                a.found.map_or(i.date.as_str(), |f| if f.released.is_empty() { &i.date } else { &f.released }),
            );
            x.tag("edition", &i.edition);
            if let Some(f) = a.found {
                x.found(f);
            }
            if i.kind == Kind::Creator {
                x.tag("studio", &i.channel);
            }
            x.ids(i.ids.iter());
            if fresh(&nfo, a) {
                for e in ["-poster", "-thumb", "-fanart", "-clearlogo"] {
                    gone(&nfo, &with_ext(file, e));
                }
            }
            text_file(&nfo, &x.done(), out);
            if artwork && let Some(f) = a.found {
                picture_file(
                    &with_ext(file, if i.kind == Kind::Creator { "-thumb" } else { "-poster" }),
                    &f.poster,
                    out,
                );
                picture_file(&with_ext(file, "-fanart"), &f.backdrop, out);
                picture_file(&with_ext(file, "-clearlogo"), &f.logo, out);
            }
        }
        Kind::MusicVideo => {
            let mut x = Nfo::new("musicvideo");
            x.tag("title", &i.title);
            x.tag("artist", &i.artist);
            x.tag("album", &i.album);
            x.num("year", i.year);
            text_file(&nfo, &x.done(), out);
        }
        Kind::Music => {
            let Some(dir) = file.parent() else { return };
            // Only in the album's own folder.
            let named = crate::text::key(&dir.file_name().unwrap_or_default().to_string_lossy());
            if i.album.is_empty() || !named.starts_with(&crate::text::key(&crate::text::safe(&i.album))) {
                return;
            }
            let path = dir.join("album.nfo");
            if !disk::exists(&path) {
                let mut x = Nfo::new("album");
                x.tag("title", &i.album);
                x.tag("artist", if i.album_artist.is_empty() { &i.artist } else { &i.album_artist });
                x.num("year", i.year);
                x.tag("genre", &i.genre);
                x.tag("musicbrainzalbumid", i.ids.get("musicbrainz-release").map_or("", |s| s));
                x.tag("musicbrainzreleasegroupid", i.ids.get("musicbrainz-release-group").map_or("", |s| s));
                text_file(&path, &x.done(), out);
            }
            if artwork && let Some(f) = a.found {
                picture_file(&dir.join("cover"), &f.poster, out);
            }
        }
        Kind::Audiobook | Kind::Book => {
            // Calibre, Audiobookshelf and Jellyfin read OPF.
            let mut o = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n{MARK}\n<package xmlns=\"http://www.idpf.org/2007/opf\" version=\"2.0\">\n  <metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:opf=\"http://www.idpf.org/2007/opf\">\n    <dc:title>{}</dc:title>\n",
                esc(&i.title)
            );
            if !i.artist.is_empty() {
                let _ = writeln!(o, "    <dc:creator opf:role=\"aut\">{}</dc:creator>", esc(&i.artist));
            }
            if let Some(y) = i.year {
                let _ = writeln!(o, "    <dc:date>{y}</dc:date>");
            }
            o.push_str("  </metadata>\n</package>\n");
            text_file(&with_ext(file, ".opf"), &o, out);
        }
        // No other server has a common file for a single game.
        _ => {}
    }
}

/// Writes a file's details the way a job asks for.
pub fn write(file: &Path, a: &About<'_>, mode: Mode, want: impl Into<Want>) -> Written {
    write_with(file, a, mode, want, None)
}

/// The same, with the name the file had before, to be kept in its Witty file.
pub fn write_with(file: &Path, a: &About<'_>, mode: Mode, want: impl Into<Want>, was: Option<&str>) -> Written {
    let want = want.into();
    let artwork = want.pictures;
    let mut out = Written::default();
    // A person's own studios come before what was found.
    let mine = a
        .found
        .zip(a.names)
        .filter(|(_, n)| n.own_companies)
        .map(|(f, n)| Found { studios: companies::studios(&n.companies), ..f.clone() });
    let a = &About { found: mine.as_ref().or(a.found), ..*a };
    // Without the info, a Witty file still says which work it belongs to: its pictures mean nothing without that.
    let bare = a.found.filter(|_| !want.info).map(|f| Found {
        source: f.source,
        id: f.id.clone(),
        ids: f.ids.clone(),
        title: f.title.clone(),
        year: f.year,
        poster: f.poster.clone(),
        backdrop: f.backdrop.clone(),
        logo: f.logo.clone(),
        ..Found::default()
    });
    let part = a.ep.filter(|_| !want.info).map(|e| Ep { overview: String::new(), ..e.clone() });
    let a = &About { found: bare.as_ref().or(a.found), ep: part.as_ref().or(a.ep), ..*a };
    if mode.witty() {
        let done = match a.info.kind {
            Kind::Music | Kind::Audiobook => witty_audio(file, a, artwork, was, &mut out),
            Kind::Game if a.info.system != crate::consoles::ARCADE => witty_game(file, a, was, &mut out),
            Kind::Game | Kind::Book => Ok(()),
            _ => witty_video(file, a, artwork, was, &mut out),
        };
        if let Err(e) = done {
            out.problems.push(e);
        }
        if a.info.kind.is_series()
            && let Some(dir) = show_dir(file, &a.info.title)
            && let Err(e) = witty_show(&dir, a, artwork, &mut out)
        {
            out.problems.push(e);
        }
    }
    if mode.standard() {
        standard(file, a, want, &mut out);
    }
    out
}
