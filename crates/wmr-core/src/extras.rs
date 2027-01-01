//! Trailers, extras and official specials of a show or film: found in the folders servers use for them, listed in the
//! `.wittyinfo`, and sorted back into those folders.
//!
//! What it is, what it goes with, and whether it is an official special are three things apart from each other.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use crate::lookup::{Ep, Order};
use crate::metadata::{Written, open, save};
use crate::rename::Step;
use crate::text::{self, ext_of};
use crate::{detect, disk};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum Sort {
    Trailer,
    BehindTheScenes,
    DeletedScene,
    Interview,
    Scene,
    Short,
    /// Also what isn't known: every server reads this folder.
    #[default]
    Featurette,
}

impl Sort {
    pub const ALL: [Sort; 7] =
        [Sort::Trailer, Sort::BehindTheScenes, Sort::DeletedScene, Sort::Interview, Sort::Scene, Sort::Short, Sort::Featurette];

    pub fn label(self) -> &'static str {
        match self {
            Sort::Trailer => "Trailer",
            Sort::BehindTheScenes => "Behind the scenes",
            Sort::DeletedScene => "Deleted scene",
            Sort::Interview => "Interview",
            Sort::Scene => "Scene or clip",
            Sort::Short => "Short film",
            Sort::Featurette => "Featurette or other",
        }
    }

    /// The folder that WittyMediaServer, Plex, Jellyfin and Emby all know.
    pub fn folder(self) -> &'static str {
        match self {
            Sort::Trailer => "Trailers",
            Sort::BehindTheScenes => "Behind The Scenes",
            Sort::DeletedScene => "Deleted Scenes",
            Sort::Interview => "Interviews",
            Sort::Scene => "Scenes",
            Sort::Short => "Shorts",
            Sort::Featurette => "Featurettes",
        }
    }

    fn word(self) -> &'static str {
        match self {
            Sort::Trailer => "trailer",
            Sort::BehindTheScenes => "behind-the-scenes",
            Sort::DeletedScene => "deleted-scene",
            Sort::Interview => "interview",
            Sort::Scene => "scene",
            Sort::Short => "short",
            Sort::Featurette => "featurette",
        }
    }

    fn of_word(w: &str) -> Sort {
        match w {
            "trailer" | "teaser" => Sort::Trailer,
            "behind-the-scenes" | "making-of" => Sort::BehindTheScenes,
            "deleted-scene" => Sort::DeletedScene,
            "interview" => Sort::Interview,
            "scene" | "clip" => Sort::Scene,
            "short" => Sort::Short,
            _ => Sort::Featurette,
        }
    }

    /// What a folder of this name holds. None when it isn't one for extras.
    pub fn of_folder(name: &str) -> Option<Sort> {
        Some(match name.trim().to_lowercase().as_str() {
            "trailers" | "trailer" => Sort::Trailer,
            "behind the scenes" | "making of" => Sort::BehindTheScenes,
            "deleted scenes" | "deleted" => Sort::DeletedScene,
            "interviews" => Sort::Interview,
            "scenes" | "clips" | "samples" => Sort::Scene,
            "shorts" => Sort::Short,
            "featurettes" | "extras" | "extra" | "other" | "bonus" | "bonus features" => Sort::Featurette,
            _ => return None,
        })
    }
}

/// `…-trailer`, `… - S01E03-deleted`: a word at the end of the name, as Plex and Jellyfin read it.
fn ending(stem: &str) -> Option<(&str, Sort)> {
    text::rx!(END, r"(?i)[-._ ](trailer|behindthescenes|deleted(?:scene)?|featurette|interview|scene|clip|short|other|extra)\d{0,2}$");
    let m = END.captures(stem)?;
    let sort = match m[1].to_lowercase().as_str() {
        "trailer" => Sort::Trailer,
        "behindthescenes" => Sort::BehindTheScenes,
        "interview" => Sort::Interview,
        "scene" | "clip" => Sort::Scene,
        "short" => Sort::Short,
        d if d.starts_with("deleted") => Sort::DeletedScene,
        _ => Sort::Featurette,
    };
    Some((stem[..m.get(0)?.start()].trim_end_matches([' ', '-', '.', '_']), sort))
}

/// A season, or one episode of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct With {
    pub season: u32,
    pub episode: Option<u32>,
}

impl With {
    pub fn label(self) -> String {
        match self.episode {
            Some(e) => format!("S{:02}E{e:02}", self.season),
            None => format!("Season {}", self.season),
        }
    }
}

/// What a service lists a special as.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Number {
    pub season: u32,
    pub episode: u32,
    pub id: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Special {
    /// Its number in season 0, the one that counts.
    pub episode: u32,
    /// The service that is from; empty when a person chose it.
    pub from: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Extra {
    pub file: PathBuf,
    pub title: String,
    pub sort: Sort,
    /// None: the whole show, or the film.
    pub with: Vec<With>,
    pub special: Option<Special>,
    /// By service, as in the format's ids: `tvdb`.
    pub numbers: BTreeMap<String, Number>,
    /// In the `.wittyinfo` already.
    pub listed: bool,
    /// Listed, and not in the folder now. It stays listed until a person takes it off.
    pub missing: bool,
    /// The entry as it was read, with what isn't known here.
    was: Map<String, Value>,
}

impl Extra {
    /// Whether the services give it different numbers.
    pub fn disputed(&self) -> bool {
        self.numbers.values().map(|n| (n.season, n.episode)).collect::<HashSet<_>>().len() > 1
    }
}

/// A show's or a film's folder and all its extras.
#[derive(Debug, Clone, PartialEq)]
pub struct Set {
    pub dir: PathBuf,
    pub witty: PathBuf,
    pub show: bool,
    pub title: String,
    pub extras: Vec<Extra>,
    /// The seasons there are folders of.
    pub seasons: Vec<u32>,
}

fn name_of(p: &Path) -> String {
    p.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

fn stem_of(p: &Path) -> String {
    let n = name_of(p);
    let e = ext_of(&n);
    if e.is_empty() { n } else { n[..n.len() - e.len() - 1].to_owned() }
}

fn is_video(p: &Path) -> bool {
    detect::VIDEO.contains(&ext_of(&name_of(p)).as_str())
}

fn entries(dir: &Path) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let (mut files, mut dirs) = (Vec::new(), Vec::new());
    for e in disk::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        match e.file_type() {
            _ if name_of(&p).starts_with('.') || detect::is_apps_own(&p) => {}
            Ok(t) if t.is_dir() => dirs.push(p),
            Ok(t) if t.is_file() => files.push(p),
            _ => {}
        }
    }
    files.sort();
    dirs.sort();
    (files, dirs)
}

/// `S01E03 - ` or `Show - S00E04 - `: the number, and what comes after it.
fn numbered(stem: &str) -> Option<(u32, u32, &str)> {
    text::rx!(NUM, r"(?i)(?:^|[\s._\-\[(])s(\d{1,4})[\s._]?e(\d{1,4})(?:[\s._\-\])]+|$)");
    let m = NUM.captures(stem)?;
    Some((m[1].parse().ok()?, m[2].parse().ok()?, &stem[m.get(0)?.end()..]))
}

/// A folder's name without its year and ids.
fn bare(s: &str) -> String {
    text::rx!(TAIL, r"\s*[\[({].*$");
    TAIL.replace(s, "").into_owned()
}

fn plain(s: &str) -> String {
    let s = if s.contains(' ') { s.to_owned() } else { s.replace(['.', '_'], " ") };
    s.trim_matches([' ', '-', '.', '_']).to_owned()
}

fn found(file: PathBuf, title: &str, sort: Sort, with: Vec<With>) -> Extra {
    Extra {
        title: plain(title),
        file,
        sort,
        with,
        special: None,
        numbers: BTreeMap::new(),
        listed: false,
        missing: false,
        was: Map::new(),
    }
}

/// Everything in a show's or a film's folder that isn't the film or an episode itself, and what is listed already.
pub fn find(dir: &Path) -> Result<Set, String> {
    drop(disk::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?);
    let (files, dirs) = entries(dir);
    let seasons: Vec<(u32, &PathBuf)> = dirs.iter().filter_map(|d| detect::season_of_dir(&name_of(d)).map(|n| (n, d))).collect();
    let videos: Vec<&PathBuf> = files.iter().filter(|f| is_video(f)).collect();
    let main: Vec<&&PathBuf> = videos.iter().filter(|v| ending(&stem_of(v)).is_none()).collect();
    let is = |n: &str| files.iter().any(|f| name_of(f).eq_ignore_ascii_case(n));
    let show = !seasons.is_empty() || is("show.wittyinfo") || is("tvshow.nfo") || main.iter().any(|v| numbered(&stem_of(v)).is_some());
    let witty = match main.first() {
        Some(v) if !show => v.with_extension("wittyinfo"),
        _ => dir.join("show.wittyinfo"),
    };
    let mut out: Vec<Extra> = Vec::new();
    let in_folders = |dirs: &[PathBuf], season: Option<u32>, out: &mut Vec<Extra>| {
        for d in dirs {
            let Some(sort) = Sort::of_folder(&name_of(d)) else { continue };
            for f in entries(d).0.into_iter().filter(|f| is_video(f)) {
                let stem = stem_of(&f);
                let (stem, sort) = ending(&stem).map_or((stem.as_str(), sort), |(s, _)| (s, sort));
                let (title, with) = match numbered(stem) {
                    Some((s, e, rest)) if s > 0 => (if rest.is_empty() { stem } else { rest }, vec![With { season: s, episode: Some(e) }]),
                    _ => (stem, season.map(|season| With { season, episode: None }).into_iter().collect()),
                };
                out.push(found(f.clone(), title, sort, with));
            }
        }
    };
    in_folders(&dirs, None, &mut out);
    for v in &videos {
        let stem = stem_of(v);
        if let Some((rest, sort)) = ending(&stem) {
            out.push(beside(v, rest, sort));
        }
    }
    for (n, d) in &seasons {
        let (files, below) = entries(d);
        in_folders(&below, Some(*n).filter(|n| *n > 0), &mut out);
        for f in files.iter().filter(|f| is_video(f)) {
            let stem = stem_of(f);
            match (ending(&stem), n) {
                (Some((rest, sort)), _) => out.push(beside(f, rest, sort)),
                (None, 0) => {
                    let at = numbered(&stem).filter(|n| n.0 == 0);
                    let mut x = found(f.clone(), at.map_or(stem.as_str(), |a| a.2), Sort::Featurette, Vec::new());
                    if x.title.is_empty() {
                        x.title = at.map_or_else(|| stem.clone(), |a| format!("Special {}", a.1));
                    }
                    x.special = at.map(|a| Special { episode: a.1, from: String::new() });
                    out.push(x);
                }
                _ => {}
            }
        }
    }
    let mut title = bare(&name_of(dir));
    if disk::exists(&witty) {
        let (p, _) = open(&witty, &witty_format::WITTYINFO)?;
        if let Some(t) = p.doc.get("/details/title").and_then(Value::as_str).filter(|t| !t.is_empty() && show) {
            title = t.to_owned();
        }
        for v in p.doc.get("/extras").and_then(Value::as_array).into_iter().flatten() {
            let Some(l) = read(dir, v) else { continue };
            match out.iter_mut().find(|x| x.file == l.file) {
                // What a person set goes before what the folder says.
                Some(x) => *x = l,
                None => out.push(Extra { missing: true, ..l }),
            }
        }
    }
    let mut n: Vec<u32> = seasons.iter().map(|s| s.0).filter(|n| *n > 0).collect();
    n.sort_unstable();
    n.dedup();
    out.sort_by_key(|x| (x.special.is_none(), x.special.as_ref().map(|s| s.episode), x.with.clone(), x.sort, crate::job::natural(&x.title)));
    Ok(Set { dir: dir.to_path_buf(), witty, show, title, extras: out, seasons: n })
}

/// One with its sort at the end of its name, beside what it goes with.
fn beside(f: &Path, rest: &str, sort: Sort) -> Extra {
    let (title, with) = match numbered(rest) {
        Some((s, e, t)) if s > 0 => (if t.is_empty() { sort.label() } else { t }, vec![With { season: s, episode: Some(e) }]),
        _ => (rest, Vec::new()),
    };
    found(f.to_path_buf(), title, sort, with)
}

fn read(dir: &Path, v: &Value) -> Option<Extra> {
    let o = v.as_object()?;
    let name = |v: &Value| v.as_str().filter(|n| witty_format::names::valid_beside(n)).map(str::to_owned);
    let mut file = dir.to_path_buf();
    for f in o.get("folders").and_then(Value::as_array).into_iter().flatten() {
        file.push(name(f)?);
    }
    file.push(name(o.get("beside")?)?);
    let n = |v: &Value| v.as_u64().and_then(|n| u32::try_from(n).ok());
    let text = |v: &Value| v.as_str().unwrap_or("").to_owned();
    let with = o.get("for").and_then(Value::as_array).into_iter().flatten();
    let special = o.get("special");
    let numbers = special.and_then(|s| s["numbers"].as_array()).into_iter().flatten();
    Some(Extra {
        title: Some(text(&v["title"])).filter(|t| !t.is_empty()).unwrap_or_else(|| plain(&stem_of(&file))),
        file,
        sort: Sort::of_word(v["kind"].as_str().unwrap_or("")),
        with: with.filter_map(|w| Some(With { season: n(&w["season"])?, episode: n(&w["episode"]) })).collect(),
        special: special.and_then(|s| Some(Special { episode: n(&s["episode"])?, from: text(&s["from"]) })),
        numbers: numbers
            .filter_map(|x| {
                let m = Number { season: n(&x["season"]).unwrap_or(0), episode: n(&x["episode"])?, id: text(&x["itemId"]), title: text(&x["title"]) };
                Some((x["system"].as_str()?.to_owned(), m))
            })
            .collect(),
        listed: true,
        missing: false,
        was: o.clone(),
    })
}

fn write(dir: &Path, x: &Extra, id: &str) -> Result<Value, String> {
    let rel = x.file.strip_prefix(dir).map_err(|_| format!("{}: it isn't in this folder", x.file.display()))?;
    let mut parts: Vec<String> = rel.iter().map(|p| p.to_string_lossy().into_owned()).collect();
    if parts.iter().any(|p| !witty_format::names::valid_beside(p)) || parts.len() > 5 {
        return Err(format!("{}: this name can't be written into the file", rel.display()));
    }
    let mut o = x.was.clone();
    let mut set = |k: &str, v: Option<Value>| {
        match v {
            Some(v) => drop(o.insert(k.into(), v)),
            None => drop(o.shift_remove(k)),
        };
    };
    set("beside", parts.pop().map(Value::from));
    set("folders", (!parts.is_empty()).then(|| parts.into()));
    set("title", (!x.title.trim().is_empty()).then(|| x.title.trim().chars().take(200).collect::<String>().into()));
    let with = x.with.iter().map(|w| w.episode.map_or_else(|| json!({"season": w.season}), |e| json!({"season": w.season, "episode": e})));
    set("for", (!x.with.is_empty()).then(|| with.collect()));
    set(
        "special",
        x.special.as_ref().map(|s| {
            let numbers: Vec<Value> = x.numbers.iter().map(|(k, n)| number(k, n)).collect();
            let mut v = json!({"episode": s.episode});
            if !s.from.is_empty() {
                v["from"] = s.from.clone().into();
            }
            if !numbers.is_empty() {
                v["numbers"] = numbers.into();
            }
            v
        }),
    );
    // A finer word that means the same stays: a teaser is a trailer here.
    if o.get("kind").and_then(Value::as_str).is_none_or(|k| Sort::of_word(k) != x.sort) {
        o.insert("kind".into(), x.sort.word().into());
    }
    if !o.contains_key("id") {
        o.shift_insert(0, "id".into(), id.into());
    }
    Ok(o.into())
}

fn number(k: &str, n: &Number) -> Value {
    let mut v = json!({"system": k, "episode": n.episode});
    if n.season > 0 {
        v["season"] = n.season.into();
    }
    if !n.id.is_empty() {
        v["itemId"] = n.id.clone().into();
    }
    if !n.title.is_empty() {
        v["title"] = n.title.chars().take(200).collect::<String>().into();
    }
    v
}

/// Lists them in the show's or film's `.wittyinfo`, in place of what was listed. The videos stay where they are.
pub fn list(set: &Set) -> Result<Written, String> {
    let (mut p, _) = open(&set.witty, &witty_format::WITTYINFO)?;
    let used: HashSet<&str> = set.extras.iter().filter_map(|x| x.was.get("id")?.as_str()).collect();
    let mut free = (1..).map(|n| format!("x{n}")).filter(|n| !used.contains(n.as_str()));
    let all = set.extras.iter().map(|x| write(&set.dir, x, &free.next().unwrap_or_default())).collect::<Result<Vec<_>, _>>()?;
    p.change(|m| {
        m.entry("scope").or_insert_with(|| if set.show { "show" } else { "item" }.into());
        if set.show {
            m.entry("work").or_insert_with(|| json!({"kind": "show", "title": set.title.chars().take(200).collect::<String>()}));
        }
        if all.is_empty() {
            m.shift_remove("extras");
        } else {
            m.insert("extras".into(), all.into());
        }
    })
    .map_err(|e| e.to_string())?;
    let mut out = Written::default();
    save(&set.witty, p, &mut out)?;
    Ok(out)
}

/// Takes in what a service lists as specials: matched by id first, then title, then the number a file has already.
/// Gives how many were matched.
pub fn numbers_from(set: &mut Set, key: &str, order: &Order) -> usize {
    let specials: Vec<&Ep> = order.eps.iter().filter(|e| e.season == 0).collect();
    let mut taken: HashSet<&str> = HashSet::new();
    let mut hits: HashMap<usize, &Ep> = HashMap::new();
    for round in 0..3 {
        for (i, x) in set.extras.iter().enumerate() {
            if hits.contains_key(&i) {
                continue;
            }
            let open = specials.iter().filter(|e| !taken.contains(e.id.as_str()));
            let hit = match round {
                0 => x.numbers.get(key).and_then(|n| open.clone().find(|e| !n.id.is_empty() && e.id == n.id)),
                1 => open
                    .map(|e| (e, text::alike(&text::key(&e.title), &text::key(&x.title))))
                    .filter(|(_, a)| *a >= 0.88)
                    .max_by(|a, b| a.1.total_cmp(&b.1))
                    .map(|(e, _)| e),
                // A number alone says little: only for a file that has nothing else, such as `Show S00E03`.
                _ => {
                    let n = x.special.as_ref().filter(|_| x.numbers.is_empty() && x.title.starts_with("Special ")).map(|s| s.episode);
                    open.clone().find(|e| Some(e.number) == n)
                }
            };
            if let Some(e) = hit {
                taken.insert(&e.id);
                hits.insert(i, e);
            }
        }
    }
    for (i, e) in &hits {
        let n = Number { season: e.season, episode: e.number, id: e.id.clone(), title: e.title.clone() };
        set.extras[*i].numbers.insert(key.to_owned(), n);
    }
    hits.len()
}

/// What lies among the specials without a number, and is listed by a service, is a special: it gets that number when it
/// is free. Gives how many did.
pub fn adopt(set: &mut Set) -> usize {
    let mut used: HashSet<u32> = set.extras.iter().filter_map(|x| x.special.as_ref()).map(|s| s.episode).collect();
    let mut n = 0;
    for x in &mut set.extras {
        let among = x.file.parent().is_some_and(|d| detect::season_of_dir(&name_of(d)) == Some(0));
        if !among || x.special.is_some() {
            continue;
        }
        if let Some((k, m)) = x.numbers.iter().find(|(_, m)| m.season == 0 && !used.contains(&m.episode)) {
            used.insert(m.episode);
            x.special = Some(Special { episode: m.episode, from: k.clone() });
            n += 1;
        }
    }
    n
}

/// Gives every special this service lists its number there: the choice for a whole show. Others keep theirs.
pub fn number_by(set: &mut Set, key: &str) -> usize {
    let mut n = 0;
    for x in &mut set.extras {
        if let Some(m) = x.numbers.get(key).filter(|m| m.season == 0) {
            x.special = Some(Special { episode: m.episode, from: key.to_owned() });
            n += 1;
        }
    }
    n
}

/// Specials that have the same number: only one of them can.
pub fn clashes(set: &Set) -> Vec<(u32, Vec<usize>)> {
    let mut by: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    for (i, x) in set.extras.iter().enumerate().filter(|(_, x)| !x.missing) {
        if let Some(s) = &x.special {
            by.entry(s.episode).or_default().push(i);
        }
    }
    by.into_iter().filter(|(_, v)| v.len() > 1).collect()
}

/// Where each goes for servers that only read folders: a special to `Season 00` under its number, the others to the
/// folder of their sort, in their season's folder when they go with just one. What lies beside a video goes along.
/// `pick` says which ones.
pub fn sorted(set: &Set, pick: impl Fn(usize) -> bool) -> Result<Vec<Step>, String> {
    if let Some((n, _)) = clashes(set).into_iter().find(|(_, v)| v.iter().any(|i| pick(*i))) {
        return Err(format!("Two specials have the number S00E{n:02}. Give one of them another first"));
    }
    let (_, dirs) = entries(&set.dir);
    // A folder that is there is used, whatever its name is.
    let season = |n: u32| {
        dirs.iter().find(|d| detect::season_of_dir(&name_of(d)) == Some(n)).cloned().unwrap_or_else(|| set.dir.join(format!("Season {n:02}")))
    };
    let mut seen: HashMap<PathBuf, Vec<PathBuf>> = HashMap::new();
    let mut gone: HashSet<PathBuf> = HashSet::new();
    let mut out: Vec<Step> = Vec::new();
    for (_, x) in set.extras.iter().enumerate().filter(|(i, x)| pick(*i) && !x.missing) {
        // A special that only waits for its number stays among them.
        let among = x.file.parent().is_some_and(|d| detect::season_of_dir(&name_of(d)) == Some(0));
        if among && x.special.is_none() && x.numbers.values().any(|n| n.season == 0) {
            continue;
        }
        let title = text::safe_part(&x.title, 60);
        let (dir, stem) = match (&x.special, x.with.as_slice()) {
            (Some(s), _) if set.show => (season(0), format!("{} - S00E{:02} - {title}", text::safe_part(&set.title, 100), s.episode)),
            (_, [w]) if set.show => {
                let e = w.episode.map_or_else(String::new, |_| format!("{} - ", w.label()));
                (season(w.season).join(x.sort.folder()), format!("{e}{title}"))
            }
            _ => (set.dir.join(x.sort.folder()), title),
        };
        let old = stem_of(&x.file);
        let from = x.file.parent().unwrap_or(&set.dir).to_path_buf();
        if dir == from && stem == old {
            continue;
        }
        // Two of the same title in one folder.
        let ext = ext_of(&name_of(&x.file));
        let clash = |s: &str| {
            let to = dir.join(format!("{s}.{ext}"));
            to != x.file && (out.iter().any(|o| o.to == to) || (disk::exists(&to) && !gone.contains(&to)))
        };
        let stem = std::iter::once(stem.clone()).chain((2..100).map(|n| format!("{stem} ({n})"))).find(|s| !clash(s)).unwrap_or(stem);
        let around = seen.entry(from.clone()).or_insert_with(|| entries(&from).0);
        for f in around.iter() {
            let n = name_of(f);
            let along = n.strip_prefix(old.as_str()).filter(|t| t.starts_with('.') || (t.starts_with('-') && !is_video(f)));
            // Another video of nearly the same name isn't something beside this one.
            if let Some(tail) = along.filter(|_| *f == x.file || !is_video(f)) {
                gone.insert(f.clone());
                out.push(Step { from: f.clone(), to: dir.join(format!("{stem}{tail}")), info: None });
            }
        }
    }
    Ok(out)
}

/// The files have new places.
pub fn moved(set: &mut Set, steps: &[Step]) {
    let to: HashMap<&Path, &Path> = steps.iter().map(|s| (s.from.as_path(), s.to.as_path())).collect();
    for x in &mut set.extras {
        if let Some(t) = to.get(x.file.as_path()) {
            x.file = t.to_path_buf();
        }
    }
}

/// The folders under this one that are a show or a film: itself, or those in it.
pub fn titles_in(root: &Path) -> Vec<PathBuf> {
    let is = |d: &Path| {
        let (files, dirs) = entries(d);
        files.iter().any(|f| is_video(f) || name_of(f).eq_ignore_ascii_case("tvshow.nfo") || name_of(f).eq_ignore_ascii_case("show.wittyinfo"))
            || dirs.iter().any(|d| detect::season_of_dir(&name_of(d)).is_some())
    };
    let (files, dirs) = entries(root);
    // Films that lie loose in one folder with others can't have extras of their own there.
    if dirs.iter().any(|d| detect::season_of_dir(&name_of(d)).is_some()) || (!files.is_empty() && is(root)) {
        return vec![root.to_path_buf()];
    }
    let mut out = Vec::new();
    for d in dirs.into_iter().take(5000) {
        if is(&d) {
            out.push(d);
        } else {
            // One level more: `TV Shows/The show`.
            out.extend(entries(&d).1.into_iter().filter(|d| is(d)));
        }
    }
    out
}

/// What each service that can be asked lists as this show's specials.
pub fn ask(st: &crate::settings::Settings, title: &str, year: Option<i32>) -> Result<Vec<(&'static str, Order)>, String> {
    let info = crate::model::Info { kind: crate::model::Kind::Episode, title: title.to_owned(), year, ..Default::default() };
    let all = crate::lookup::search(st, &info)?;
    let mut out: Vec<(&str, Order)> = Vec::new();
    let mut problem = None;
    for f in all.iter().filter(|f| f.score >= crate::job::SURE) {
        let key = crate::titles::service_key(f.source);
        if out.iter().any(|(k, _)| *k == key) {
            continue;
        }
        match crate::lookup::orders(st, f) {
            Ok(o) => out.extend(o.into_iter().next().map(|o| (key, o))),
            Err(e) => problem = Some(e),
        }
    }
    match problem {
        Some(e) if out.is_empty() => Err(e),
        _ if out.is_empty() => Err(format!("No service knows a show called “{title}” for sure")),
        _ => Ok(out),
    }
}

/// What subtitles are searched by. A special has a number the services know; another extra has only its title.
pub fn item(set: &Set, x: &Extra) -> crate::job::Item {
    use crate::model::Kind;
    let mut it = crate::job::Item::new(x.file.clone(), None);
    let year = it.info.year;
    it.info = match &x.special {
        Some(s) if set.show => crate::model::Info {
            kind: Kind::Episode,
            title: set.title.clone(),
            season: Some(0),
            episodes: vec![s.episode],
            episode_title: x.title.clone(),
            ..Default::default()
        },
        _ => crate::model::Info { kind: Kind::Movie, title: format!("{} {}", set.title, x.title), year, ..Default::default() },
    };
    it.info.locked = true;
    it.picked = true;
    it
}
