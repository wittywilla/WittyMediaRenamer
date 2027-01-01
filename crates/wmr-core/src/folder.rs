//! Files that lie around videos, against what their `.wittyinfo` holds: packing them in, taking them out, and seeing
//! what one side has and the other hasn't. Nothing is ever taken for deleted because it is missing on one side.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value};
use witty_format::Package;

use crate::metadata::{Written, open, save};
use crate::submatch::{Timing, Type, retimed};
use crate::text::ext_of;
use crate::{detect, disk, lang};

/// What an item is.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum What {
    Info,
    /// A role of the format, and which of those with that role.
    Picture(&'static str, usize),
    /// What stands between the video's name and the end: `en.forced.srt`.
    Subtitle(String),
}

impl What {
    pub fn label(&self) -> String {
        match self {
            What::Info => "Info (.nfo)".into(),
            What::Picture(role, n) => {
                let name = match *role {
                    "poster" => "Poster",
                    "backdrop" => "Background picture",
                    "logo" => "Logo",
                    "thumb" => "Small picture",
                    "banner" => "Banner",
                    "clearart" => "Clear art",
                    _ => "Disc picture",
                };
                if *n > 1 { format!("{name} {n}") } else { name.into() }
            }
            What::Subtitle(tail) => {
                let words: Vec<&str> = tail.split('.').collect();
                let l = words.iter().find_map(|w| lang::code(w)).map_or_else(|| "Subtitle".into(), lang::name);
                let kind = if words.contains(&"forced") {
                    ", foreign parts only"
                } else if words.contains(&"sdh") {
                    ", with sounds"
                } else {
                    ""
                };
                format!("Subtitle: {l}{kind}")
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// Only a file in the folder.
    Loose,
    /// Only in the `.wittyinfo`.
    Inside,
    Same,
    /// On both sides, and not alike.
    Differs,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Thing {
    pub what: What,
    pub state: State,
    /// The file in the folder, there or to be.
    pub file: PathBuf,
    /// The member inside, there or to be.
    pub member: String,
}

/// A `.wittyinfo`, there or to be, with all that belongs to it.
#[derive(Debug, Clone, PartialEq)]
pub struct Owner {
    pub witty: PathBuf,
    /// The video it is about; none for a show.
    pub video: Option<PathBuf>,
    pub things: Vec<Thing>,
    /// Why it can't be read.
    pub problem: Option<String>,
    /// There is no video of its name: it was renamed or deleted without it.
    pub alone: bool,
}

impl Owner {
    pub fn name(&self) -> String {
        if self.alone {
            return name_of(&self.witty);
        }
        let p = self.video.as_deref().unwrap_or_else(|| self.witty.parent().unwrap_or(&self.witty));
        p.file_name().unwrap_or_default().to_string_lossy().into_owned()
    }

    /// What it has neither inside nor beside it.
    pub fn lacks(&self) -> Vec<&'static str> {
        if self.problem.is_some() || self.alone {
            return Vec::new();
        }
        let has = |f: fn(&What) -> bool| self.things.iter().any(|t| f(&t.what));
        let mut out = Vec::new();
        if !has(|w| *w == What::Info) {
            out.push("info");
        }
        if !has(|w| matches!(w, What::Picture("poster" | "thumb", _))) {
            out.push("picture");
        }
        if self.video.is_some() && !has(|w| matches!(w, What::Subtitle(_))) {
            out.push("subtitles");
        }
        out
    }
}

const NFO: &str = "wittymediarenamer/info.nfo";
const MOST_DIRS: usize = 20_000;

fn name_of(p: &Path) -> String {
    p.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// `poster`, `fanart2`, `clearlogo`: which picture a word says.
fn role(word: &str) -> Option<(&'static str, usize)> {
    let w = word.to_ascii_lowercase();
    let stem = w.trim_end_matches(|c: char| c.is_ascii_digit()).trim_end_matches('-');
    let n = w[stem.len()..].trim_start_matches('-').parse().unwrap_or(1).clamp(1, 32);
    let r = match stem {
        "poster" | "cover" | "folder" | "movie" => "poster",
        "fanart" | "backdrop" | "background" => "backdrop",
        "thumb" | "landscape" => "thumb",
        "logo" | "clearlogo" => "logo",
        "banner" => "banner",
        "clearart" => "clearart",
        "disc" | "discart" => "disc",
        _ => return None,
    };
    Some((r, n))
}

/// The word other servers know a role by.
fn word(role: &str) -> &str {
    match role {
        "backdrop" => "fanart",
        "logo" => "clearlogo",
        r => r,
    }
}

const PICTURES: [&str; 4] = ["jpg", "jpeg", "png", "webp"];
const TEXTS: [&str; 4] = ["srt", "vtt", "ass", "ssa"];

/// What a file is to a video, by what follows the video's name.
fn after(tail: &str) -> Option<What> {
    // A bare `.nfo` would read as a name without an ending.
    let ext = ext_of(&format!("x{tail}"));
    if ext == "nfo" && tail.len() == 4 {
        return Some(What::Info);
    }
    if TEXTS.contains(&ext.as_str()) && tail.starts_with('.') {
        let t = tail[1..].to_lowercase();
        // One without a language is just `.srt`.
        return Some(What::Subtitle(if t == ext { format!("und.{ext}") } else { t }));
    }
    if PICTURES.contains(&ext.as_str()) {
        let mid = &tail[..tail.len() - ext.len() - 1];
        if mid.is_empty() {
            return Some(What::Picture("poster", 1));
        }
        let (r, n) = role(mid.strip_prefix(['-', '.'])?)?;
        return Some(What::Picture(r, n));
    }
    None
}

/// What a file is to its whole folder: `poster.jpg`, `movie.nfo`.
fn of_folder(name: &str, show: bool) -> Option<What> {
    let ext = ext_of(name);
    let stem = name[..name.len().saturating_sub(ext.len() + 1)].to_ascii_lowercase();
    if ext == "nfo" {
        return (stem == if show { "tvshow" } else { "movie" }).then_some(What::Info);
    }
    if !PICTURES.contains(&ext.as_str()) {
        return None;
    }
    let (r, n) = role(&stem)?;
    Some(What::Picture(r, n))
}

fn is_season(name: &str) -> bool {
    crate::text::rx!(SEASON, r"(?i)^(?:season|series|staffel|saison|specials?|s)[\s._-]*\d*$");
    SEASON.is_match(name)
}

/// Every video and show under a folder with what lies around it and what its `.wittyinfo` holds. `on` is told how many
/// folders were read, and stops the rest by giving `false`.
pub fn scan(root: &Path, mut on: impl FnMut(usize) -> bool) -> Result<Vec<Owner>, String> {
    drop(disk::read_dir(root).map_err(|e| format!("{}: {e}", root.display()))?);
    let mut out = Vec::new();
    let mut dirs = vec![(root.to_path_buf(), 0)];
    let mut n = 0;
    while let Some((dir, deep)) = dirs.pop() {
        n += 1;
        if n > MOST_DIRS || !on(n) {
            break;
        }
        let (mut files, mut below) = (Vec::new(), Vec::new());
        for e in disk::read_dir(&dir).into_iter().flatten().flatten() {
            let p = e.path();
            if name_of(&p).starts_with('.') || crate::detect::is_apps_own(&p) {
                continue;
            }
            match e.file_type() {
                Ok(t) if t.is_dir() => below.push(p),
                Ok(t) if t.is_file() => files.push(p),
                _ => {}
            }
        }
        files.sort();
        below.sort();
        look(&dir, &files, &below, &mut out);
        if deep < 8 {
            dirs.extend(below.into_iter().rev().map(|d| (d, deep + 1)));
        }
    }
    Ok(out)
}

fn look(dir: &Path, files: &[PathBuf], below: &[PathBuf], out: &mut Vec<Owner>) {
    let ext = |p: &Path| ext_of(&name_of(p));
    let mut videos: Vec<(&PathBuf, String)> = files
        .iter()
        .filter(|p| detect::VIDEO.contains(&ext(p).as_str()))
        .map(|p| (p, p.file_stem().unwrap_or_default().to_string_lossy().into_owned()))
        .collect();
    // The longest name first: `Film 2.srt` isn't `Film`'s.
    videos.sort_by_key(|v| std::cmp::Reverse(v.1.len()));
    let has = |n: &str| files.iter().any(|f| name_of(f).eq_ignore_ascii_case(n));
    let show = has("show.wittyinfo") || has("tvshow.nfo") || (videos.is_empty() && below.iter().any(|d| is_season(&name_of(d))));
    let alone = videos.len() == 1 && !show && !is_season(&name_of(dir));
    let mut lists: Vec<Vec<(What, PathBuf)>> = vec![Vec::new(); videos.len()];
    let mut of_show = Vec::new();
    for f in files {
        let name = name_of(f);
        let own = videos.iter().position(|(_, stem)| name.starts_with(stem.as_str()) && after(&name[stem.len()..]).is_some());
        if let Some(i) = own {
            if let Some(w) = after(&name[videos[i].1.len()..]) {
                lists[i].push((w, f.clone()));
            }
        } else if let Some(w) = of_folder(&name, show) {
            if show {
                of_show.push((w, f.clone()));
            } else if alone {
                lists[0].push((w, f.clone()));
            }
        }
    }
    if show {
        out.extend(owner(dir.join("show.wittyinfo"), None, of_show));
    }
    let mut all: Vec<_> = videos.iter().zip(lists).collect();
    all.sort_by_key(|((p, _), _)| (*p).clone());
    for ((p, _), l) in all {
        out.extend(owner(p.with_extension("wittyinfo"), Some((*p).clone()), l));
    }
    for f in files.iter().filter(|f| ext(f) == "wittyinfo") {
        let own = f.file_stem().unwrap_or_default().to_string_lossy();
        // `show` and `season` are for the folder. A disc or a game has one too.
        let folder = ["show", "season"].contains(&own.to_lowercase().as_str());
        let other = files.iter().chain(below).any(|o| o != f && (name_of(o) == own || (o.with_extension("") == f.with_extension("") && after(&name_of(o)[own.len()..]).is_none())));
        if !folder && !other {
            out.extend(owner(f.clone(), Some(f.with_extension("")), Vec::new()).map(|o| Owner { alone: true, ..o }));
        }
    }
}

fn owner(witty: PathBuf, video: Option<PathBuf>, loose: Vec<(What, PathBuf)>) -> Option<Owner> {
    let mut o = Owner { witty, video, things: Vec::new(), problem: None, alone: false };
    let p = match open(&o.witty, &witty_format::WITTYINFO) {
        Ok((p, _)) => p,
        Err(e) => {
            o.problem = Some(e);
            return Some(o);
        }
    };
    let inside = held(&p);
    for (what, file) in loose {
        // `poster.jpg` and `Film-poster.jpg` are the same thing twice: the first counts.
        if o.things.iter().any(|t| t.what == what) {
            continue;
        }
        let there = inside.iter().find(|(w, _)| *w == what || same_subtitle(w, &what));
        let (state, member) = match there {
            None => (State::Loose, String::new()),
            // Info that was never a file: an `.nfo` is only the same when it was made from it.
            Some((_, m)) if m.is_empty() => {
                let made = nfo(&p, o.video.is_none());
                (if disk::read(&file).is_ok_and(|b| b == made.as_bytes()) { State::Same } else { State::Loose }, String::new())
            }
            Some((_, m)) => {
                let alike = disk::read(&file).is_ok_and(|b| same(&p, &what, m, &b));
                (if alike { State::Same } else { State::Differs }, m.clone())
            }
        };
        o.things.push(Thing { what, state, file, member });
    }
    for (what, member) in inside {
        if !o.things.iter().any(|t| t.what == what || same_subtitle(&t.what, &what)) {
            let file = place(&o, &what, &member);
            o.things.push(Thing { what, state: State::Inside, file, member });
        }
    }
    o.things.sort_by(|a, b| a.what.cmp(&b.what));
    (!o.things.is_empty() || o.video.is_some()).then_some(o)
}

/// `en` and `eng` are the same language.
fn same_subtitle(a: &What, b: &What) -> bool {
    let (What::Subtitle(a), What::Subtitle(b)) = (a, b) else { return false };
    let plain = |s: &str| s.split('.').map(|w| lang::code(w).unwrap_or(w).to_owned()).collect::<Vec<_>>();
    plain(a) == plain(b)
}

/// All a `.wittyinfo` holds that can also be a file of its own.
fn held(p: &Package) -> Vec<(What, String)> {
    let mut out = Vec::new();
    let text = |k: &str| p.doc.get(k).and_then(Value::as_str).is_some_and(|s| !s.is_empty());
    if p.files.contains_key(NFO) {
        out.push((What::Info, NFO.to_owned()));
    } else if text("/details/title") || text("/work/title") {
        out.push((What::Info, String::new()));
    }
    for r in ["poster", "backdrop", "logo", "thumb", "banner", "clearart", "disc"] {
        let all = p.pictures_of(r).into_iter().filter(|m| p.files.contains_key(m)).enumerate();
        out.extend(all.map(|(n, m)| (What::Picture(r, n + 1), m)));
    }
    for s in p.doc.get("/subtitles").and_then(Value::as_array).into_iter().flatten() {
        if let Some(f) = s["file"].as_str().filter(|f| p.files.contains_key(*f)) {
            out.push((What::Subtitle(f.trim_start_matches("subtitles/").replace('/', ".").to_lowercase()), f.to_owned()));
        }
    }
    out
}

fn entry<'a>(p: &'a Package, member: &str) -> Option<&'a Value> {
    p.doc.get("/subtitles").and_then(Value::as_array)?.iter().find(|s| s["file"] == member)
}

/// What a member is as a file of its own.
fn as_file(p: &Package, o: &Owner, what: &What, member: &str) -> Option<Vec<u8>> {
    let b = || p.files.get(member).map(|b| b.to_vec());
    match what {
        What::Info if member.is_empty() => Some(nfo(p, o.video.is_none()).into_bytes()),
        What::Subtitle(_) => {
            // Other players know nothing of a saved offset: the times themselves are moved.
            let e = entry(p, member)?;
            let t = Timing { offset: e["offset"].as_f64().unwrap_or(0.0), rate: e["rate"].as_f64().unwrap_or(1.0) };
            let b = b()?;
            if t == Timing::default() { Some(b) } else { Some(retimed(&crate::subs::to_utf8(&b), t).into_bytes()) }
        }
        _ => b(),
    }
}

fn same(p: &Package, what: &What, member: &str, loose: &[u8]) -> bool {
    let Some(b) = p.files.get(member) else {
        // The info was never a file: whether an .nfo says the same can't be told by its bytes.
        return false;
    };
    if b.as_slice() == loose {
        return true;
    }
    let What::Subtitle(_) = what else { return false };
    let (a, b) = (crate::subs::to_utf8(b), crate::subs::to_utf8(loose));
    let o = Owner { witty: PathBuf::new(), video: Some(PathBuf::new()), things: Vec::new(), problem: None, alone: false };
    a == b || as_file(p, &o, what, member).is_some_and(|t| t == b.as_bytes())
}

/// Where a member goes as a file.
fn place(o: &Owner, what: &What, member: &str) -> PathBuf {
    let ext = ext_of(member);
    let n = |n: usize| if n > 1 { n.to_string() } else { String::new() };
    match (&o.video, what) {
        (None, What::Info) => o.witty.with_file_name("tvshow.nfo"),
        (None, What::Picture(r, k)) => o.witty.with_file_name(format!("{}{}.{ext}", word(r), n(*k))),
        (None, What::Subtitle(t)) => o.witty.with_file_name(t),
        (Some(v), w) => {
            let stem = v.file_stem().unwrap_or_default().to_string_lossy();
            v.with_file_name(match w {
                What::Info => format!("{stem}.nfo"),
                What::Picture(r, k) => format!("{stem}-{}{}.{ext}", word(r), n(*k)),
                What::Subtitle(t) => format!("{stem}.{}", t.strip_prefix("und.").unwrap_or(t)),
            })
        }
    }
}

/// The info as an `.nfo`, for servers that read those.
fn nfo(p: &Package, show: bool) -> String {
    let esc = crate::metadata::esc;
    let get = |k: &str| p.doc.get(k).cloned().unwrap_or_default();
    let root = match get("/work/kind").as_str() {
        _ if show => "tvshow",
        Some("episode") => "episodedetails",
        _ => "movie",
    };
    let mut s = format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<{root}>\n");
    let mut put = |tag: &str, v: &Value| {
        let t = match v {
            Value::String(t) => t.clone(),
            Value::Number(n) => n.to_string(),
            _ => return,
        };
        if !t.is_empty() {
            s += &format!("  <{tag}>{}</{tag}>\n", esc(&t));
        }
    };
    let title = Some(get("/details/title")).filter(|t| !t.is_null()).unwrap_or_else(|| get("/work/title"));
    put("title", &title);
    put("showtitle", &get("/work/partOf/title"));
    put("season", &get("/work/season"));
    put("episode", &get("/work/episode"));
    put("originaltitle", &get("/details/originalTitle"));
    put("year", &Some(get("/details/year")).filter(|y| !y.is_null()).unwrap_or_else(|| get("/work/year")));
    put(if root == "movie" { "premiered" } else { "aired" }, &get("/details/releaseDate"));
    put("plot", &get("/details/overview"));
    put("tagline", &get("/details/tagline"));
    put("mpaa", &get("/details/contentRating"));
    for (from, tag) in [("/details/genres", "genre"), ("/details/studios", "studio"), ("/details/countries", "country")] {
        get(from).as_array().into_iter().flatten().for_each(|v| put(tag, v));
    }
    for (k, v) in get("/work/ids").as_object().into_iter().flatten() {
        if let Some(v) = v.as_str().filter(|_| k.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')) {
            s += &format!("  <uniqueid type=\"{k}\">{}</uniqueid>\n", esc(v));
        }
    }
    s + &format!("</{root}>\n")
}

/// Takes what an `.nfo` says into the details that are still empty.
fn read_nfo(m: &mut Map<String, Value>, text: &str) {
    let tag = |t: &str| -> Option<String> {
        let (a, b) = (format!("<{t}>"), format!("</{t}>"));
        let i = text.find(&a)? + a.len();
        let raw = &text[i..i + text[i..].find(&b)?];
        let raw = raw.trim().trim_start_matches("<![CDATA[").trim_end_matches("]]>");
        let s = raw.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&");
        let s = crate::vet::harmless(&s);
        (!s.is_empty() && !s.contains('<')).then_some(s)
    };
    let Some(d) = m.entry("details").or_insert_with(|| Value::Object(Map::new())).as_object_mut() else { return };
    let all = [("title", "title", 200), ("originalTitle", "originaltitle", 200), ("tagline", "tagline", 200), ("overview", "plot", 20_000)];
    for (to, from, most) in all {
        if !d.contains_key(to) && let Some(v) = tag(from) {
            d.insert(to.into(), v.chars().take(most).collect::<String>().into());
        }
    }
    if !d.contains_key("year") && let Some(y) = tag("year").and_then(|y| y.parse::<u32>().ok()).filter(|y| (1800..2200).contains(y)) {
        d.insert("year".into(), y.into());
    }
    if d.is_empty() {
        m.shift_remove("details");
    }
}

/// Which way an item goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Go {
    #[default]
    Leave,
    /// The file in the folder goes into the `.wittyinfo`, in place of what is there.
    Pack,
    /// What is inside becomes a file in the folder, in place of one that is there.
    Unpack,
}

/// Where a file goes that is replaced or not needed any more. Never away for good.
pub type Bin<'a> = &'a dyn Fn(&Path) -> Result<(), String>;

/// Does what was chosen for the items of one owner. With `clear`, files that are surely inside go into the bin.
/// Gives how many were done, and what went wrong.
pub fn carry_out(o: &Owner, go: &[Go], clear: bool, bin: Bin<'_>) -> (usize, Vec<String>) {
    let (mut done, mut bad) = (0, Vec::new());
    let each = |want: Go| o.things.iter().zip(go).filter(move |(_, g)| **g == want).map(|(t, _)| t);
    let said = |t: &Thing, e: &dyn std::fmt::Display| format!("{}, {}: {e}", o.name(), t.what.label());
    let packing: Vec<&Thing> = each(Go::Pack).filter(|t| t.state != State::Inside).collect();
    let mut packed: Vec<(&Thing, Vec<u8>)> = Vec::new();
    if !packing.is_empty() {
        let (mut p, _) = match open(&o.witty, &witty_format::WITTYINFO) {
            Ok(p) => p,
            Err(e) => return (0, vec![e]),
        };
        let cut = o.video.as_deref().filter(|_| p.doc.get("/cuts/0").is_none()).and_then(crate::metadata::cut_of);
        let scope = if o.video.is_none() { "show" } else { "item" };
        let ready = p.change(|m| {
            m.entry("scope").or_insert_with(|| scope.into());
            if let Some(c) = cut {
                m.insert("cuts".into(), Value::Array(vec![c]));
            }
        });
        if let Err(e) = ready {
            return (0, vec![e.to_string()]);
        }
        for t in packing {
            let r = disk::read(&t.file).map_err(|e| e.to_string()).and_then(|b| put(&mut p, t, &b).map(|()| b));
            match r {
                Ok(b) => packed.push((t, b)),
                Err(e) => bad.push(said(t, &e)),
            }
        }
        if !packed.is_empty()
            && let Err(e) = save(&o.witty, p, &mut Written::default())
        {
            bad.push(e);
            packed.clear();
        }
        // Read again from the disk: only what is really there counts.
        let there = open(&o.witty, &witty_format::WITTYINFO).map(|(p, _)| p);
        for (t, b) in packed {
            let ok = there.as_ref().is_ok_and(|p| {
                held(p).iter().any(|(w, m)| (*w == t.what || same_subtitle(w, &t.what)) && same(p, &t.what, m, &b))
            });
            if !ok {
                bad.push(said(t, &"it couldn't be found again inside, so the file stays where it is"));
                continue;
            }
            done += 1;
            if clear && let Err(e) = bin(&t.file) {
                bad.push(said(t, &format!("packed, but the file is still in the folder: {e}")));
            }
        }
    }
    let out: Vec<&Thing> = each(Go::Unpack).filter(|t| t.state != State::Loose).collect();
    if !out.is_empty() {
        match open(&o.witty, &witty_format::WITTYINFO) {
            Err(e) => bad.push(e),
            Ok((p, _)) => {
                for t in out {
                    let r = as_file(&p, o, &t.what, &t.member).ok_or_else(|| "it isn't inside any more".to_owned()).and_then(|b| {
                        if disk::exists(&t.file) {
                            if t.state != State::Differs {
                                return Err("a file of this name is there already".into());
                            }
                            bin(&t.file)?;
                        }
                        crate::settings::write_whole(&t.file, &b, false).map_err(|e| e.to_string())
                    });
                    match r {
                        Ok(()) => done += 1,
                        Err(e) => bad.push(said(t, &e)),
                    }
                }
            }
        }
    }
    (done, bad)
}

fn put(p: &mut Package, t: &Thing, b: &[u8]) -> Result<(), String> {
    let err = |e: witty_format::Error| e.to_string();
    match &t.what {
        What::Info => {
            let text = crate::subs::to_utf8(b);
            p.add_file(NFO, b.to_vec()).map_err(err)?;
            p.change(|m| read_nfo(m, &text)).map_err(err)
        }
        What::Picture(role, n) => {
            // One that is replaced keeps its place among those with its role.
            let old = p.pictures_of(role).get(n - 1).cloned();
            let new = p.put_picture(role, b.to_vec(), *n > 1 || old.is_none()).map_err(err)?;
            if let Some(o) = old.filter(|o| *n > 1 && *o != new) {
                p.remove_pictures(role, Some(&o)).map_err(err)?;
            }
            Ok(())
        }
        What::Subtitle(tail) => {
            let member = if t.member.is_empty() { format!("subtitles/{}", crate::text::safe_part(tail, 0)) } else { t.member.clone() };
            let mut e = entry(p, &member).and_then(Value::as_object).cloned().unwrap_or_default();
            // Its times are the file's own now.
            e.shift_remove("offset");
            e.shift_remove("rate");
            let words: Vec<&str> = tail.split('.').collect();
            if let Some(l) = words.iter().find_map(|w| lang::code(w)) {
                e.insert("language".into(), l.into());
            }
            let kind = if words.contains(&"forced") {
                Type::Forced
            } else if words.iter().any(|w| ["sdh", "cc"].contains(w)) {
                Type::Sdh
            } else {
                Type::Full
            };
            e.insert("kind".into(), kind.word().into());
            p.put_subtitle(&member, crate::subs::to_utf8(b).into_bytes(), e).map_err(err)
        }
    }
}

/// What a `.wittyinfo` holds, for a person: a name and what it says.
pub fn inside(witty: &Path) -> Result<Vec<(&'static str, String)>, String> {
    let size = disk::metadata(witty).map_err(|e| e.to_string())?.len();
    let (p, _) = open(witty, &witty_format::WITTYINFO)?;
    let text = |k: &str| match p.doc.get(k) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "),
        _ => String::new(),
    };
    let first = |a: &str, b: &str| Some(text(a)).filter(|t| !t.is_empty()).unwrap_or_else(|| text(b));
    let count = |k: &str| p.doc.get(k).and_then(Value::as_array).map_or(0, Vec::len);
    let number = |n: usize| if n > 0 { n.to_string() } else { String::new() };
    let mut out = vec![("Title", first("/details/title", "/work/title")), ("Show", text("/work/partOf/title"))];
    if p.doc.get("/work/episode").is_some() {
        out.push(("Episode", format!("S{:0>2}E{:0>2}", text("/work/season"), text("/work/episode"))));
    }
    out.extend([("Year", first("/details/year", "/work/year")), ("Genres", text("/details/genres")), ("Studios", text("/details/studios")), ("About", text("/details/overview"))]);
    let all = held(&p);
    let names = |f: fn(&What) -> bool| all.iter().filter(|(w, _)| f(w)).map(|(w, _)| w.label()).collect::<Vec<_>>().join(", ");
    out.push(("Pictures", names(|w| matches!(w, What::Picture(..)))));
    out.push(("Subtitles", names(|w| matches!(w, What::Subtitle(_))).replace("Subtitle: ", "")));
    out.push(("Chapters", number(count("/chapters"))));
    out.push(("Parts to skip", number(count("/segments"))));
    out.push(("People", number(count("/people"))));
    out.push(("Extras listed", number(count("/extras"))));
    out.push(("Size", if size < 1_000_000 { format!("{} KB", size.div_ceil(1000)) } else { format!("{:.1} MB", size as f64 / 1e6) }));
    out.retain(|(_, v)| !v.is_empty());
    Ok(out)
}
